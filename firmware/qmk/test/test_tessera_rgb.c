// Host test of the QMK module: compiles tessera_rgb.c against the stand-ins in this folder and
// plays the protocol that Tessera's `qmk` backend speaks. Run by the `firmware` job of
// .github/workflows/ci.yml:
//   cc -std=gnu11 -Wall -Wextra -Wstrict-prototypes -Werror -Ifirmware/qmk/test -Ifirmware/qmk
//      firmware/qmk/tessera_rgb.c firmware/qmk/test/test_tessera_rgb.c -o test_tessera_rgb
//   ./test_tessera_rgb
// SPDX-License-Identifier: MIT

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "quantum.h"
#include "raw_hid.h"
#include "tessera_rgb.h"

// A keyboard with a power limit (-DRGB_MATRIX_MAXIMUM_BRIGHTNESS=150) shows scaled colours.
#ifdef RGB_MATRIX_MAXIMUM_BRIGHTNESS
#    define TEST_MAX RGB_MATRIX_MAXIMUM_BRIGHTNESS
#else
#    define TEST_MAX 255
#endif
#define SCALED(v) ((uint8_t)((v) * TEST_MAX / 255))

led_config_t g_led_config;

static uint32_t now;
static uint8_t  sent[32];
static int      sends;
static uint8_t  shown[TEST_LED_COUNT][3];
static int      painted;
static int      failures;

uint32_t timer_read32(void) {
    return now;
}

uint32_t timer_elapsed32(uint32_t last) {
    return now - last;
}

void raw_hid_send(uint8_t *data, uint8_t length) {
    if (length != sizeof sent) {
        printf("raw_hid_send with %u bytes\n", length);
        failures++;
        return;
    }
    memcpy(sent, data, sizeof sent);
    sends++;
}

void rgb_matrix_set_color(int index, uint8_t red, uint8_t green, uint8_t blue) {
    if (index < 0 || index >= TEST_LED_COUNT) {
        printf("rgb_matrix_set_color(%d) out of range\n", index);
        failures++;
        return;
    }
    shown[index][0] = red;
    shown[index][1] = green;
    shown[index][2] = blue;
    painted++;
}

#define CHECK(cond)                                                      \
    do {                                                                 \
        if (!(cond)) {                                                   \
            printf("%s:%d: check failed: %s\n", __FILE__, __LINE__, #cond); \
            failures++;                                                  \
        }                                                                \
    } while (0)

static bool receive(uint8_t b0, uint8_t b1, uint8_t b2, uint8_t b3, const uint8_t *rest, size_t rest_len) {
    uint8_t report[32] = {b0, b1, b2, b3};
    if (rest_len > 0) {
        memcpy(report + 4, rest, rest_len);
    }
    return tessera_rgb_receive(report, sizeof report);
}

static void render_all(void) {
    memset(shown, 0, sizeof shown);
    painted = 0;
    tessera_rgb_render(0, TEST_LED_COUNT);
}

int main(void) {
    for (int i = 0; i < TEST_LED_COUNT; i++) {
        g_led_config.point[i].x = (uint8_t)(i * 10);
        g_led_config.point[i].y = (uint8_t)(i + 1);
        g_led_config.flags[i]   = (uint8_t)(i % 4);
    }

    // Handshake: version, LED count and LEDs per packet.
    CHECK(receive(0xE0, 'T', 'S', 'R', NULL, 0));
    CHECK(sends == 1);
    const uint8_t hello[8] = {0xE0, 'T', 'S', 'R', 1, TEST_LED_COUNT, 0, 9};
    CHECK(memcmp(sent, hello, sizeof hello) == 0);
    // Another E0 report (a different protocol's command) is not ours.
    CHECK(!receive(0xE0, 'X', 'Y', 'Z', NULL, 0));
    CHECK(sends == 1);

    // LED positions: the last packet holds the remaining two LEDs.
    CHECK(receive(0xE1, 18, 0, 0, NULL, 0));
    CHECK(sent[0] == 0xE1 && sent[1] == 18 && sent[2] == 0 && sent[3] == 2);
    CHECK(sent[4] == 180 && sent[5] == 19 && sent[6] == 2);
    CHECK(sent[7] == 190 && sent[8] == 20 && sent[9] == 3);
    CHECK(sent[10] == 0);
    // Past the end: no LEDs.
    CHECK(receive(0xE1, 0, 1, 0, NULL, 0));
    CHECK(sent[3] == 0);

    // Not active before the first frame: the keyboard's own effect shows.
    CHECK(!tessera_rgb_active());
    render_all();
    CHECK(painted == 0);

    // A frame for LEDs 1 to 3.
    const uint8_t colors[9] = {10, 20, 30, 40, 50, 60, 70, 80, 90};
    now = 1000;
    CHECK(receive(0xE2, 1, 0, 3, colors, sizeof colors));
    CHECK(tessera_rgb_active());
    render_all();
    CHECK(painted == TEST_LED_COUNT);
    CHECK(shown[1][0] == SCALED(10) && shown[1][1] == SCALED(20) && shown[1][2] == SCALED(30));
    CHECK(shown[3][0] == SCALED(70) && shown[3][1] == SCALED(80) && shown[3][2] == SCALED(90));
    // Full white stays within the keyboard's brightness limit.
    const uint8_t white[3] = {255, 255, 255};
    CHECK(receive(0xE2, 5, 0, 1, white, sizeof white));
    render_all();
    CHECK(shown[5][0] == TEST_MAX && shown[5][1] == TEST_MAX && shown[5][2] == TEST_MAX);

    // A count beyond 9 or beyond the last LED writes nothing outside the matrix.
    uint8_t many[28];
    memset(many, 0xAB, sizeof many);
    CHECK(receive(0xE2, TEST_LED_COUNT - 1, 0, 200, many, sizeof many));
    render_all();
    CHECK(shown[TEST_LED_COUNT - 1][0] == SCALED(0xAB));
    CHECK(receive(0xE2, 0xFF, 0xFF, 9, many, sizeof many));

    // Without frames the keyboard takes over again after TESSERA_RGB_TIMEOUT ms.
    now = 1000 + 2500;
    CHECK(tessera_rgb_active());
    now = 1000 + 2501;
    CHECK(!tessera_rgb_active());
    render_all();
    CHECK(painted == 0);

    // Release hands the LEDs back right away.
    CHECK(receive(0xE2, 0, 0, 1, colors, 3));
    CHECK(tessera_rgb_active());
    CHECK(receive(0xE3, 0, 0, 0, NULL, 0));
    CHECK(!tessera_rgb_active());

    // Other reports (VIA, Vial) and short reports are left to the caller.
    CHECK(!receive(0x01, 0, 0, 0, NULL, 0));
    uint8_t short_report[8] = {0xE0, 'T', 'S', 'R'};
    CHECK(!tessera_rgb_receive(short_report, sizeof short_report));

    if (failures != 0) {
        printf("%d check(s) failed\n", failures);
        return EXIT_FAILURE;
    }
    printf("tessera_rgb: all checks passed\n");
    return EXIT_SUCCESS;
}
