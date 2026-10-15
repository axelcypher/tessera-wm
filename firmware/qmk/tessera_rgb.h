// Tessera RGB module for QMK: lets Tessera drive every LED of the RGB matrix over raw HID.
// See docs/rgb.md, section "A QMK keyboard", for the setup.
#pragma once

#include <stdbool.h>
#include <stdint.h>

// Handles a raw HID report from Tessera. Returns true if it was one (the caller does nothing
// else with it). Call it from raw_hid_receive() or, with VIA, from via_command_kb().
bool tessera_rgb_receive(uint8_t *data, uint8_t length);

// Paints the colours received from Tessera while it drives the keyboard. Call it from
// rgb_matrix_indicators_advanced_user().
void tessera_rgb_render(uint8_t led_min, uint8_t led_max);

// Whether Tessera currently drives the LEDs.
bool tessera_rgb_active(void);
