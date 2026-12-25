//! Read one regular entry at a time. Callers enforce their own path and
//! expansion limits. No archive-supplied permissions are applied on disk.
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, IntoRawFd};

#[repr(C)]
struct Input {
    name: *const c_char,
    data: *const u8,
    length: u64,
}

extern "C" {
    fn cyime_zip_open(fd: c_int, error: *mut c_int) -> *mut c_void;
    fn cyime_zip_entry(
        zip: *mut c_void,
        index: u64,
        name: *mut *const c_char,
        size: *mut u64,
    ) -> *mut c_void;
    fn cyime_zip_write(fd: c_int, files: *const Input, count: usize) -> c_int;
    fn zip_discard(zip: *mut c_void);
    fn zip_get_num_entries(zip: *mut c_void, flags: u32) -> i64;
    fn zip_name_locate(zip: *mut c_void, name: *const c_char, flags: u32) -> i64;
    fn zip_fread(entry: *mut c_void, buffer: *mut u8, size: u64) -> i64;
    fn zip_fclose(entry: *mut c_void) -> c_int;
}

pub struct Archive {
    raw: *mut c_void,
    count: usize,
}

pub struct Entry<'a> {
    _archive: &'a mut Archive,
    raw: *mut c_void,
    name: String,
    size: u64,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

impl Archive {
    pub fn new(file: File) -> io::Result<Self> {
        let mut error = 0;
        // SAFETY: on success zip_fdopen takes ownership. On failure File still owns the fd.
        let raw = unsafe { cyime_zip_open(file.as_raw_fd(), &mut error) };
        if raw.is_null() {
            return Err(invalid(format!("libzip open error {error}")));
        }
        let _ = file.into_raw_fd();
        let mut archive = Self { raw, count: 0 };
        // SAFETY: raw stays open until the archive is dropped.
        archive.count = usize::try_from(unsafe { zip_get_num_entries(raw, 0) })
            .map_err(|_| invalid("invalid entry count"))?;
        Ok(archive)
    }

    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn by_name(&mut self, name: &str) -> io::Result<Entry<'_>> {
        let name = CString::new(name)?;
        // SAFETY: valid archive and NUL-terminated name for the whole call.
        let index = unsafe { zip_name_locate(self.raw, name.as_ptr(), 0) };
        self.by_index(usize::try_from(index).map_err(|_| invalid("unknown ZIP entry"))?)
    }

    pub fn by_index(&mut self, index: usize) -> io::Result<Entry<'_>> {
        let mut name = std::ptr::null();
        let mut size = 0;
        // SAFETY: out parameters are valid and the exclusive archive borrow
        // outlives the returned entry, including its final zip_fclose.
        let raw = unsafe { cyime_zip_entry(self.raw, index as u64, &mut name, &mut size) };
        if raw.is_null() {
            return Err(invalid(format!(
                "unsafe, encrypted or unreadable ZIP entry {index}"
            )));
        }
        let mut entry = Entry {
            _archive: self,
            raw,
            name: String::new(),
            size,
        };
        // SAFETY: the successful stat provided a name owned by the open archive.
        entry.name = unsafe { CStr::from_ptr(name) }
            .to_str()
            .map_err(|_| invalid("invalid ZIP filename"))?
            .to_owned();
        Ok(entry)
    }
}

impl Drop for Archive {
    fn drop(&mut self) {
        // SAFETY: unique owner. All borrowed entries have been released.
        unsafe { zip_discard(self.raw) }
    }
}

impl Entry<'_> {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn size(&self) -> u64 {
        self.size
    }
}

impl Read for Entry<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // SAFETY: the slice is writable for exactly the length passed.
        let n = unsafe { zip_fread(self.raw, buf.as_mut_ptr(), buf.len() as u64) };
        usize::try_from(n).map_err(|_| invalid(format!("corrupt ZIP entry {}", self.name)))
    }
}

impl Drop for Entry<'_> {
    fn drop(&mut self) {
        // SAFETY: this entry owns exactly one open file.
        unsafe {
            zip_fclose(self.raw);
        }
    }
}

pub fn write_snapshot<'a>(
    file: &File,
    entries: impl Iterator<Item = (&'a str, &'a [u8])>,
) -> io::Result<()> {
    let entries = entries
        .map(|(name, bytes)| CString::new(name).map(|n| (n, bytes)))
        .collect::<Result<Vec<_>, _>>()?;
    let inputs = entries
        .iter()
        .map(|(name, bytes)| Input {
            name: name.as_ptr(),
            data: bytes.as_ptr(),
            length: bytes.len() as u64,
        })
        .collect::<Vec<_>>();
    // SAFETY: all names, buffers and the descriptor live until the synchronous
    // call has consumed all sources and released the archive.
    if unsafe { cyime_zip_write(file.as_raw_fd(), inputs.as_ptr(), inputs.len()) } != 0 {
        return Err(io::Error::other("could not write ZIP snapshot"));
    }
    Ok(())
}
