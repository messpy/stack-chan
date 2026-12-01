from pathlib import Path
import subprocess
import tempfile
import unittest


class IRPulseNormalizationTest(unittest.TestCase):
    def test_rmt_intervals_are_normalized_before_replay(self):
        firmware = Path(__file__).resolve().parents[1]
        source = (firmware / 'host/app/archive-ir-native.c').read_text()
        decoder = source.split('static size_t decode_pulses', 1)[1].split('void xs_archive_ir_receive_poll', 1)[0]
        harness = '''
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
typedef struct {
    uint16_t duration0;
    bool level0;
    uint16_t duration1;
    bool level1;
} rmt_symbol_word_t;
''' + 'static size_t decode_pulses' + decoder + '''
int main(void) {
    uint16_t out[5] = {0};
    const rmt_symbol_word_t split[] = {
        {1300, true, 500, false},
        {100, false, 500, true},
        {560, false, 15000, true},
    };
    assert(decode_pulses(split, 3, out, 5) == 3);
    assert(out[0] == 600 && out[1] == 500 && out[2] == 560);
    const rmt_symbol_word_t terminated[] = {
        {9000, false, 4500, true},
        {560, false, 0, true},
        {2000, true, 500, false},
    };
    assert(decode_pulses(terminated, 3, out, 5) == 3);
    assert(out[0] == 9000 && out[1] == 4500 && out[2] == 560);
    assert(decode_pulses(terminated, 3, out, 2) == 0);
    const rmt_symbol_word_t oversized[] = {{14000, false, 5000, false}};
    assert(decode_pulses(oversized, 1, out, 5) == 0);
    return 0;
}
'''
        with tempfile.TemporaryDirectory() as temp:
            file = Path(temp) / 'ir.c'
            executable = Path(temp) / 'ir'
            file.write_text(harness)
            subprocess.run(['cc', '-std=c99', '-Wall', '-Wextra', '-Werror',
                            str(file), '-o', str(executable)], check=True)
            subprocess.run([str(executable)], check=True)
