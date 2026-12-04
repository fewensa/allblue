#include <allblue/allblue.h>
#include <stdlib.h>

int main(void) {
    allblue_tcp_endpoint_t ep = {.struct_size = sizeof(ep), .host = "127.0.0.1",
                                 .port = (uint16_t)atoi(getenv("TCP_PORT"))};
    allblue_channel_t *channel = NULL;
    if (allblue_open_tcp(&ep, &channel) != ALLBLUE_OK) return 1;
    const uint8_t request = 0x41;
    uint8_t reply = 0;
    int failed = allblue_channel_write(channel, &request, 1, ALLBLUE_WRITE_DEFAULT) != ALLBLUE_OK ||
                 allblue_channel_read_exact(channel, &reply, 1, 5000) != ALLBLUE_OK || reply != 0x42;
    if (allblue_channel_close(channel) != ALLBLUE_OK) failed = 1;
    allblue_channel_free(channel);
    return failed;
}
