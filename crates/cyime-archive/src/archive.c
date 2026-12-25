// Keep libzip constants and version-dependent zip_stat_t on the C side.
#include <zip.h>
#include <errno.h>
#include <unistd.h>

zip_t *cyime_zip_open(int fd, int *error) {
    return zip_fdopen(fd, ZIP_CHECKCONS, error);
}

zip_file_t *cyime_zip_entry(zip_t *zip, zip_uint64_t index,
                            const char **name, zip_uint64_t *size) {
    zip_stat_t st;
    zip_uint8_t system;
    zip_uint32_t attrs;
    const zip_uint64_t required = ZIP_STAT_NAME | ZIP_STAT_SIZE | ZIP_STAT_ENCRYPTION_METHOD;
    if (zip_stat_index(zip, index, 0, &st) < 0 || (st.valid & required) != required ||
        st.encryption_method != ZIP_EM_NONE ||
        zip_file_get_external_attributes(zip, index, 0, &system, &attrs) < 0) {
        return NULL;
    }
    if (system == ZIP_OPSYS_UNIX) {
        unsigned kind = (attrs >> 16) & 0170000;
        if (kind && kind != 0100000 && kind != 0040000) {
            return NULL; // symlinks, devices and other non-regular objects
        }
    }
    *name = st.name;
    *size = st.size;
    return zip_fopen_index(zip, index, 0);
}

struct cyime_file {
    const char *name;
    const void *data;
    zip_uint64_t length;
};

// Borrow the bounded snapshot through zip_close. Copy compressed output into
// the already-open private file so libzip never replaces a caller-owned path.
int cyime_zip_write(int fd, const struct cyime_file *files, size_t count) {
    zip_source_t *out = zip_source_buffer_create(NULL, 0, 0, NULL);
    if (!out) return -1;
    zip_t *zip = zip_open_from_source(out, ZIP_TRUNCATE | ZIP_CREATE, NULL);
    if (!zip) {
        zip_source_free(out);
        return -1;
    }
    zip_source_keep(out);
    for (size_t i = 0; i < count; ++i) {
        zip_source_t *src = zip_source_buffer(zip, files[i].data, files[i].length, 0);
        if (!src) goto fail;
        zip_int64_t index = zip_file_add(zip, files[i].name, src, ZIP_FL_ENC_UTF_8);
        if (index < 0) {
            zip_source_free(src);
            goto fail;
        }
        if (zip_file_set_external_attributes(zip, index, 0, ZIP_OPSYS_UNIX, 0100600u << 16) ||
            zip_set_file_compression(zip, index, ZIP_CM_DEFLATE, 0)) goto fail;
    }
    if (zip_close(zip) < 0) goto fail;
    zip = NULL;
    if (zip_source_open(out) < 0) goto fail;
    char buffer[65536];
    zip_int64_t n;
    while ((n = zip_source_read(out, buffer, sizeof(buffer))) > 0) {
        for (zip_int64_t at = 0; at < n;) {
            ssize_t written = write(fd, buffer + at, (size_t)(n - at));
            if (written < 0 && errno == EINTR) continue;
            if (written <= 0) {
                zip_source_close(out);
                goto fail;
            }
            at += written;
        }
    }
    int result = zip_source_close(out);
    zip_source_free(out);
    return n == 0 && result == 0 ? 0 : -1;
fail:
    if (zip) zip_discard(zip);
    zip_source_free(out);
    return -1;
}
