// Stand-ins for the QMK declarations tessera_rgb.c uses, so that CI can compile and test the
// module on a PC without a QMK checkout (see test_tessera_rgb.c). Not part of the firmware.
#pragma once

#include <stdbool.h>
#include <stdint.h>

#define TEST_LED_COUNT 20

#ifdef TEST_LEGACY_QMK
// QMK before 0.19 called the LED count DRIVER_LED_TOTAL.
#    define DRIVER_LED_TOTAL TEST_LED_COUNT
#else
#    define RGB_MATRIX_LED_COUNT TEST_LED_COUNT
#endif

typedef struct {
    uint8_t x;
    uint8_t y;
} led_point_t;

typedef struct {
    uint8_t     matrix_co[1][1];
    led_point_t point[TEST_LED_COUNT];
    uint8_t     flags[TEST_LED_COUNT];
} led_config_t;

extern led_config_t g_led_config;

uint32_t timer_read32(void);
uint32_t timer_elapsed32(uint32_t last);
void     rgb_matrix_set_color(int index, uint8_t red, uint8_t green, uint8_t blue);
