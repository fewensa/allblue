#include <allblue/allblue.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc != 2 && argc != 3) {
        return 2;
    }
    unsigned long expected = strtoul(argv[1], NULL, 0);
    uint32_t mask = allblue_supported_transports();
    if (mask != expected) {
        fprintf(stderr, "Expected transport mask %lu, got %u\n", expected, mask);
        return 1;
    }
    if (argc == 3) {
        struct allblue_device_t *devices = NULL;
        size_t count = 0;
        allblue_status_t status = allblue_devices(ALLBLUE_TRANSPORT_USB, NULL, NULL, &devices, &count);
        if (status != ALLBLUE_ERR_UNSUPPORTED) {
            if (devices != NULL) {
                allblue_devices_free(devices, count);
            }
            fprintf(stderr, "USB enumeration returned %d\n", status);
            return 1;
        }
        const char *message = allblue_last_error_message();
        if (message == NULL || strstr(message, argv[2]) == NULL) {
            fprintf(stderr, "Unexpected USB diagnostic: %s\n", message != NULL ? message : "(empty)");
            return 1;
        }
        printf("USB diagnostic: %s\n", message);
    }
    printf("Verified transport mask: %u\n", mask);
    return 0;
}
