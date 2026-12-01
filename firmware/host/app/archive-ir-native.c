#include "xs.h"
#include "xsmc.h"
#include "mc.defines.h"
#include "driver/rmt_tx.h"
#include "driver/rmt_rx.h"
#include "driver/rmt_encoder.h"
#include "freertos/FreeRTOS.h"
#include "freertos/queue.h"
#include "esp_log.h"
#include <string.h>
// The StackChan body routes IR TX to GPIO5 and IR RX to GPIO10.
#ifndef MODDEF_STACKCHANIR_BUILTIN
#define MODDEF_STACKCHANIR_BUILTIN 0
#endif
static int valid_pin(int pin, int built_in_pin) {
    return pin == 1 || pin == 2 || (MODDEF_STACKCHANIR_BUILTIN && pin == built_in_pin);
}
void xs_archive_ir_builtin_available(xsMachine *the) {
    xsmcSetBoolean(xsResult, MODDEF_STACKCHANIR_BUILTIN);
}
static rmt_channel_handle_t receiver;
static rmt_channel_handle_t transmitter;
static rmt_encoder_handle_t transmit_encoder;
static bool transmitter_enabled;
static int transmitter_pin;
static int transmitter_carrier;
// The driver may still reference the payload if waiting for completion times out.
static rmt_symbol_word_t transmit_symbols[512];
static const char *const tx_tag = "archive-ir-tx";

static esp_err_t close_transmitter(void) {
    esp_err_t result;
    if (transmitter_enabled) {
        result = rmt_disable(transmitter);
        if (result != ESP_OK) return result;
        transmitter_enabled = false;
    }
    if (transmitter) {
        result = rmt_del_channel(transmitter);
        if (result != ESP_OK) return result;
        transmitter = NULL;
        ESP_LOGI(tx_tag, "Released TX channel GPIO%d", transmitter_pin);
    }
    if (transmit_encoder) {
        result = rmt_del_encoder(transmit_encoder);
        if (result != ESP_OK) return result;
        transmit_encoder = NULL;
    }
    return ESP_OK;
}

static esp_err_t prepare_transmitter(int pin, int carrier) {
    if (transmitter_enabled && transmitter_pin == pin && transmitter_carrier == carrier) {
        // Reuse only after the previous transaction has finished.
        return rmt_tx_wait_all_done(transmitter, 0);
    }
    esp_err_t result = close_transmitter();
    if (result != ESP_OK) return result;
    transmitter_pin = pin;
    transmitter_carrier = carrier;
    const rmt_tx_channel_config_t cfg = {
        .gpio_num = pin, .clk_src = RMT_CLK_SRC_DEFAULT, .resolution_hz = 1000000,
        .mem_block_symbols = 64, .trans_queue_depth = 1,
    };
    const rmt_carrier_config_t wave = {.frequency_hz = carrier, .duty_cycle = .50};
    const rmt_copy_encoder_config_t copy = {};
    result = rmt_new_tx_channel(&cfg, &transmitter);
    if (result == ESP_OK) result = rmt_apply_carrier(transmitter, &wave);
    if (result == ESP_OK) result = rmt_new_copy_encoder(&copy, &transmit_encoder);
    if (result == ESP_OK) result = rmt_enable(transmitter);
    if (result == ESP_OK) {
        transmitter_enabled = true;
        ESP_LOGI(tx_tag, "Holding TX channel GPIO%d carrier=%d Hz", pin, carrier);
    }
    return result;
}
static QueueHandle_t received;
static bool trace_mode;
static rmt_symbol_word_t symbols[512] __attribute__((aligned(64)));
static bool on_receive(rmt_channel_handle_t channel, const rmt_rx_done_event_data_t *event, void *arg) {
    BaseType_t wake = pdFALSE;
    xQueueSendFromISR(received, event, &wake);
    return wake == pdTRUE;
}
static void close_receiver(void) {
    if (receiver) { rmt_disable(receiver); rmt_del_channel(receiver); receiver = NULL; }
    if (received) { vQueueDelete(received); received = NULL; }
}
static esp_err_t arm_receiver(void) {
    // The S3 filters against the 80 MHz RMT group clock, with at most
    // 255 ticks. 2 us uses 160 ticks, below the shortest learned IR pulse.
    const rmt_receive_config_t timing = {
        .signal_range_min_ns = 2000,
        .signal_range_max_ns = trace_mode ? 150000000 : 15000000,
    };
    return rmt_receive(receiver, symbols, sizeof(symbols), &timing);
}

static void rearm_after_noise(xsMachine *the) {
    if (arm_receiver() != ESP_OK) {
        close_receiver();
        xsUnknownError("IR receiver could not resume");
    }
    xsmcSetNull(xsResult);
}

void xs_archive_ir_close(xsMachine *the) { close_receiver(); }
void xs_archive_ir_receive_start(xsMachine *the) {
    int pin = xsmcToInteger(xsArg(0));
    if (!valid_pin(pin, 10)) xsRangeError("Invalid IR receive pin");
    close_receiver();
    esp_err_t result = close_transmitter();
    if (result != ESP_OK) {
        ESP_LOGW(tx_tag, "Release before RX failed (%d)", result);
        xsUnknownError("IR receiver setup failed (%d)", result);
    }
    trace_mode = xsmcArgc > 1 && xsmcToBoolean(xsArg(1));
    received = xQueueCreate(1, sizeof(rmt_rx_done_event_data_t));
    if (!received) xsUnknownError("IR memory unavailable");
    rmt_rx_channel_config_t cfg = {.gpio_num=pin,.clk_src=RMT_CLK_SRC_DEFAULT,.resolution_hz=trace_mode ? 100000 : 1000000,.mem_block_symbols=512,.flags.with_dma=1};
    rmt_rx_event_callbacks_t callbacks = {.on_recv_done=on_receive};
    result = rmt_new_rx_channel(&cfg, &receiver);
    if (result == ESP_OK) result = rmt_rx_register_event_callbacks(receiver, &callbacks, NULL);
    if (result == ESP_OK) result = rmt_enable(receiver);
    if (result == ESP_OK) result = arm_receiver();
    if (result != ESP_OK) {
        close_receiver();
        xsUnknownError("IR receiver setup failed (%d)", result);
    }
}
// The demodulator drives a mark low. Normalize successive runs before the
// transmitter uses array parity to recreate alternating marks and spaces.
static size_t decode_pulses(const rmt_symbol_word_t *frame, size_t count,
                            uint16_t *durations, size_t capacity) {
    size_t n = 0;
    bool level = true;
    bool end = false;
    for (size_t i = 0; i < count && !end; i++) {
        uint16_t parts[] = {frame[i].duration0, frame[i].duration1};
        bool levels[] = {frame[i].level0, frame[i].level1};
        for (size_t j = 0; j < 2; j++) {
            if (!parts[j]) {
                end = true;
                break;
            }
            if (!n && levels[j]) continue;
            if (n && levels[j] == level) {
                uint32_t combined = (uint32_t)durations[n - 1] + parts[j];
                if (combined > 15000) return 0;
                durations[n - 1] = (uint16_t)combined;
            } else {
                if (n == capacity) return 0;
                durations[n++] = parts[j];
                level = levels[j];
            }
        }
    }
    // After the final mark the TX hardware already drives the line idle.
    if (n && level) n--;
    return n;
}

void xs_archive_ir_receive_poll(xsMachine *the) {
    rmt_rx_done_event_data_t event;
    if (!receiver || !received || xQueueReceive(received, &event, 0) != pdTRUE) { xsmcSetNull(xsResult); return; }
    const size_t count = event.num_symbols;
    const rmt_symbol_word_t *frame = event.received_symbols;
    if (trace_mode) {
        if (count >= 512) {
            close_receiver();
            xsUnknownError("IR diagnostic capture exceeded the symbol buffer");
        }
        // 100 kHz allows a continuous 150 ms gap before RX terminates, with
        // 10 us precision. Preserve levels and inter-frame gaps for analysis.
        int32_t signed_durations[1024];
        size_t n = 0;
        for (size_t i = 0; i < count; i++) {
            if (!frame[i].duration0) break;
            signed_durations[n++] = (frame[i].level0 ? -10 : 10) * (int32_t)frame[i].duration0;
            if (!frame[i].duration1) break;
            signed_durations[n++] = (frame[i].level1 ? -10 : 10) * (int32_t)frame[i].duration1;
        }
        close_receiver();
        xsmcSetArrayBuffer(xsResult, signed_durations, n * sizeof(int32_t));
        return;
    }
    if (count < 2 || count >= 512) {
        rearm_after_noise(the);
        return;
    }
    uint16_t durations[512];
    const size_t n = decode_pulses(frame, count, durations, sizeof(durations) / sizeof(durations[0]));
    uint32_t total = 0;
    bool valid = n >= 3 && n <= 512;
    for (size_t i = 0; valid && i < n; i++) {
        total += durations[i];
        valid = durations[i] >= 100 && durations[i] <= 15000 && total <= 250000;
    }
    if (!valid) {
        rearm_after_noise(the);
        return;
    }
    close_receiver();
    xsmcSetArrayBuffer(xsResult, durations, n * sizeof(uint16_t));
}
void xs_archive_ir_transmit(xsMachine *the) {
    int pin=xsmcToInteger(xsArg(0)),carrier=xsmcToInteger(xsArg(2));
    void *data; xsUnsignedValue bytes;
    xsmcGetBufferReadable(xsArg(1),&data,&bytes);
    if (!valid_pin(pin, 5)||carrier<30000||carrier>56000||bytes<6||bytes>2048||bytes%2||receiver) xsRangeError("Invalid IR transmission");
    uint16_t *durations=data; size_t n=bytes/2; uint32_t total=0;
    for (size_t i=0;i<n;i++) {
        uint16_t d; memcpy(&d,durations+i,2);
        if (d<100||d>15000) xsRangeError("Invalid IR pulse");
        total+=d;
    }
    if(total>250000) xsRangeError("IR frame too long");
    esp_err_t result = prepare_transmitter(pin, carrier);
    if (result == ESP_OK) {
        size_t symbol_count = (n + 1) / 2;
        memset(transmit_symbols, 0, symbol_count * sizeof(transmit_symbols[0]));
        for (size_t i = 0; i < n; i++) {
            uint16_t duration;
            memcpy(&duration, durations + i, sizeof(duration));
            if (i & 1) {
                transmit_symbols[i / 2].duration1 = duration;
            } else {
                transmit_symbols[i / 2].duration0 = duration;
                transmit_symbols[i / 2].level0 = 1;
            }
        }
        const rmt_transmit_config_t send = {.loop_count = 0, .flags.eot_level = 0};
        result = rmt_transmit(transmitter, transmit_encoder, transmit_symbols,
                              symbol_count * sizeof(transmit_symbols[0]), &send);
        if (result == ESP_OK) result = rmt_tx_wait_all_done(transmitter, 500);
    }
    if (result != ESP_OK) {
        esp_err_t cleanup = close_transmitter();
        ESP_LOGW(tx_tag, "TX failed (%d), release result=%d", result, cleanup);
        xsUnknownError("IR transmit failed");
    }
    xsmcSetBoolean(xsResult,1);
}
