// Tessera RGB module for QMK: lets Tessera drive every LED of the RGB matrix over raw HID.
//
// Protocol (32-byte raw HID reports, little endian; command bytes outside VIA's and Vial's):
//   E0 'T' 'S' 'R' version            -> E0 'T' 'S' 'R' 1 count_lo count_hi 9
//   E1 start_lo start_hi              -> E1 start_lo start_hi n (x y flags) x n   (n <= 9)
//   E2 start_lo start_hi n (r g b) x n                                          (no reply)
//   E3                                 release: back to the keyboard's own effect (no reply)
// Without frames for TESSERA_RGB_TIMEOUT ms the keyboard shows its own effect again. The
// colours are scaled to the keyboard's RGB_MATRIX_MAXIMUM_BRIGHTNESS, the limit that keeps all
// LEDs at full white within the USB power budget, as QMK's own effects are.
//
// SPDX-License-Identifier: MIT

#include "quantum.h"
#include "raw_hid.h"
#include "tessera_rgb.h"

#ifndef TESSERA_RGB_TIMEOUT
#    define TESSERA_RGB_TIMEOUT 2500
#endif

#ifndef RGB_MATRIX_LED_COUNT
#    define RGB_MATRIX_LED_COUNT DRIVER_LED_TOTAL
#endif

#ifndef RGB_MATRIX_MAXIMUM_BRIGHTNESS
#    define RGB_MATRIX_MAXIMUM_BRIGHTNESS 255
#endif

#define TSR_HELLO 0xE0
#define TSR_LED_INFO 0xE1
#define TSR_SET_LEDS 0xE2
#define TSR_RELEASE 0xE3
#define TSR_VERSION 1
#define TSR_PER_PACKET 9
#define TSR_REPORT 32

static uint8_t  tsr_colors[RGB_MATRIX_LED_COUNT][3];
static bool     tsr_active = false;
static uint32_t tsr_last   = 0;

bool tessera_rgb_active(void) {
    if (tsr_active && timer_elapsed32(tsr_last) > TESSERA_RGB_TIMEOUT) {
        tsr_active = false;
    }
    return tsr_active;
}

static void tsr_send(uint8_t *reply) {
    raw_hid_send(reply, TSR_REPORT);
}

bool tessera_rgb_receive(uint8_t *data, uint8_t length) {
    if (length < TSR_REPORT) {
        return false;
    }
    uint16_t start = (uint16_t)(data[1] | (data[2] << 8));
    switch (data[0]) {
        case TSR_HELLO: {
            if (data[1] != 'T' || data[2] != 'S' || data[3] != 'R') {
                return false;
            }
            uint8_t reply[TSR_REPORT] = {TSR_HELLO, 'T', 'S', 'R', TSR_VERSION, RGB_MATRIX_LED_COUNT & 0xFF, RGB_MATRIX_LED_COUNT >> 8, TSR_PER_PACKET};
            tsr_send(reply);
            return true;
        }
        case TSR_LED_INFO: {
            uint8_t reply[TSR_REPORT] = {TSR_LED_INFO, data[1], data[2], 0};
            uint8_t n                 = 0;
            for (; n < TSR_PER_PACKET && start + n < RGB_MATRIX_LED_COUNT; n++) {
                reply[4 + n * 3] = g_led_config.point[start + n].x;
                reply[5 + n * 3] = g_led_config.point[start + n].y;
                reply[6 + n * 3] = g_led_config.flags[start + n];
            }
            reply[3] = n;
            tsr_send(reply);
            return true;
        }
        case TSR_SET_LEDS: {
            uint8_t n = data[3] > TSR_PER_PACKET ? TSR_PER_PACKET : data[3];
            for (uint8_t i = 0; i < n && start + i < RGB_MATRIX_LED_COUNT; i++) {
                tsr_colors[start + i][0] = data[4 + i * 3];
                tsr_colors[start + i][1] = data[5 + i * 3];
                tsr_colors[start + i][2] = data[6 + i * 3];
            }
            tsr_active = true;
            tsr_last   = timer_read32();
            return true;
        }
        case TSR_RELEASE:
            tsr_active = false;
            return true;
        default:
            return false;
    }
}

// A received channel value scaled to RGB_MATRIX_MAXIMUM_BRIGHTNESS (never above it).
static uint8_t tsr_limit(uint8_t value) {
    return (uint8_t)((uint16_t)value * (uint16_t)RGB_MATRIX_MAXIMUM_BRIGHTNESS / 255u);
}

void tessera_rgb_render(uint8_t led_min, uint8_t led_max) {
    if (!tessera_rgb_active()) {
        return;
    }
    for (uint8_t i = led_min; i < led_max && i < RGB_MATRIX_LED_COUNT; i++) {
        rgb_matrix_set_color(i, tsr_limit(tsr_colors[i][0]), tsr_limit(tsr_colors[i][1]),
                             tsr_limit(tsr_colors[i][2]));
    }
}
