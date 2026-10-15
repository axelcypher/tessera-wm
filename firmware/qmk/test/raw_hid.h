// Stand-in for QMK's raw_hid.h (see quantum.h in this folder). Not part of the firmware.
#pragma once

#include <stdint.h>

void raw_hid_send(uint8_t *data, uint8_t length);
