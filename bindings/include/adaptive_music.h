/*
 * Atmosphere 再生コアの C ABI（crates/music-ffi）。
 *
 * - 文字列は UTF-8 の NUL 終端。ライブラリが返した文字列は atm_string_free で解放する。
 * - 構造の大きいデータ（検証結果・再生状況・遷移ログ）は JSON で返す。
 * - 失敗時は AtmStatus を返し、理由は同じスレッドの atm_last_error で取得する。
 * - 1 つのセッションを複数スレッドから同時に呼ばないこと（音声出力は内部で同期する）。
 *
 * ライブラリ名: libatmosphere.dylib / atmosphere.dll / libatmosphere.so
 */
#ifndef ATMOSPHERE_ADAPTIVE_MUSIC_H
#define ATMOSPHERE_ADAPTIVE_MUSIC_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define ATM_ABI_VERSION 1

typedef enum AtmStatus {
    ATM_OK = 0,
    ATM_INVALID_ARGUMENT = 1, /* NULL・UTF-8 でない文字列など */
    ATM_LOAD = 2,             /* プロジェクトや素材を読み込めない */
    ATM_NOT_FOUND = 3,        /* パラメーター・Trigger の ID が無い */
    ATM_OUTPUT = 4,           /* 出力機器を使えない */
    ATM_BUSY = 5,             /* 出力機器で再生中のため実行できない */
    ATM_PANIC = 6             /* 内部エラー */
} AtmStatus;

/* atm_session_open の placeholder */
#define ATM_PLACEHOLDER_NEVER 0u   /* 見つからない素材は無音 */
#define ATM_PLACEHOLDER_MISSING 1u /* 見つからない素材だけ仮音源 */
#define ATM_PLACEHOLDER_ALWAYS 2u  /* すべて仮音源 */

typedef struct AtmSession AtmSession;

uint32_t atm_abi_version(void);
char *atm_last_error(void);
void atm_string_free(char *text);

/* {"ok": bool, "error"?: string, "diagnostics": [{"severity", "path", "message"}]} */
char *atm_project_check(const char *path);

AtmStatus atm_session_open(const char *path, uint32_t placeholder, AtmSession **out);
void atm_session_free(AtmSession *session);

/* {"name", "sampleRate", "bpm", "framesPerBar", "stems": [...], "diagnostics": [...]} */
char *atm_session_info(AtmSession *session);

AtmStatus atm_session_set_parameter(AtmSession *session, const char *id, double value);
AtmStatus atm_session_trigger(AtmSession *session, const char *id);

/* 空間配置。placed = 0 で配置を外す（素材のステレオのまま）。
 * azimuth: 度、0 = 正面、左回りが正（+90 = 真左）/ elevation: 度、上が正 / distance: メートル。範囲外は丸める */
AtmStatus atm_session_set_layer_position(AtmSession *session, const char *id, uint32_t placed,
                                         double azimuth, double elevation, double distance);
AtmStatus atm_session_set_stinger_position(AtmSession *session, const char *id, uint32_t placed,
                                           double azimuth, double elevation, double distance);

/* ステレオ・インターリーブ。out は frames * 2 個。再生中は ATM_BUSY */
AtmStatus atm_session_render(AtmSession *session, float *out, size_t frames);

AtmStatus atm_session_play(AtmSession *session);
AtmStatus atm_session_stop(AtmSession *session);

/* {"playing", "frame", "seconds", "position", "state", "segment", "segmentBar", "segmentBars",
 *  "pending": {...} | null, "activeLayers": [...], "parameters": [{"id", "value"}],
 *  "log": [遷移ログ], "droppedLog", "outputError"?} */
char *atm_session_poll(AtmSession *session);

#ifdef __cplusplus
}
#endif

#endif /* ATMOSPHERE_ADAPTIVE_MUSIC_H */
