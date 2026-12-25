// Include the system headers here so ICU's versioned symbols stay out of Rust.
#include <unicode/utrans.h>

UTransliterator *cyime_traditional_open(void) {
    UErrorCode error = U_ZERO_ERROR;
    return utrans_openU(u"Simplified-Traditional", -1, UTRANS_FORWARD,
                        NULL, 0, NULL, &error);
}

void cyime_traditional_close(UTransliterator *handle) {
    utrans_close(handle);
}

int32_t cyime_traditional_convert(UTransliterator *handle, UChar *text,
                                  int32_t length, int32_t capacity) {
    UErrorCode error = U_ZERO_ERROR;
    int32_t limit = length;
    utrans_transUChars(handle, text, &length, capacity, 0, &limit, &error);
    return U_SUCCESS(error) ? length : -1;
}
