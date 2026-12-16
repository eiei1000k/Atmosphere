//! Atmosphere 再生コアの C ABI。
//!
//! 制作アプリ（C#）と、④以降の Unity プラグインが同じ関数を呼ぶ。宣言は
//! `bindings/include/adaptive_music.h`、C# からの呼び出しは `bindings/csharp`。
//!
//! 規約:
//! - 文字列は UTF-8 の NUL 終端。返された文字列は [`atm_string_free`] で解放する。
//! - 構造の大きいデータ（検証結果・再生状況・遷移ログ）は JSON で返し、ABI を小さく保つ。
//! - 失敗した関数は [`AtmStatus`] を返し、理由は同じスレッドの [`atm_last_error`] で取れる。
//! - パニックは境界で止め、[`AtmStatus::Panic`] にする。

mod output;
pub mod session;

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use music_runtime::PlaceholderPolicy;
use music_runtime::music_models::SpatialPosition;
use serde::Serialize;

pub use session::{Session, SessionError};

/// ABI の版。互換性のない変更をしたら増やす。
pub const ABI_VERSION: u32 = 1;

/// 関数の結果。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtmStatus {
    Ok = 0,
    /// 引数が不正（NULL・UTF-8 でない文字列など）。
    InvalidArgument = 1,
    /// プロジェクトや素材を読み込めない。
    Load = 2,
    /// 指定した ID のパラメーター・Trigger・レイヤー・Stinger が無い。
    NotFound = 3,
    /// 出力機器を使えない。
    Output = 4,
    /// 出力機器で再生中のため実行できない。
    Busy = 5,
    /// 内部でパニックした。
    Panic = 6,
}

/// 素材が見つからないときの扱い（[`atm_session_open`] の `placeholder`）。
pub const ATM_PLACEHOLDER_NEVER: u32 = 0;
pub const ATM_PLACEHOLDER_MISSING: u32 = 1;
pub const ATM_PLACEHOLDER_ALWAYS: u32 = 2;

thread_local! {
    static LAST_ERROR: RefCell<Option<CString>> = const { RefCell::new(None) };
}

fn set_error(message: impl Into<String>) {
    let text = message.into().replace('\0', " ");
    LAST_ERROR.with(|slot| *slot.borrow_mut() = CString::new(text).ok());
}

fn clear_error() {
    LAST_ERROR.with(|slot| *slot.borrow_mut() = None);
}

fn fail(status: AtmStatus, message: impl Into<String>) -> AtmStatus {
    set_error(message);
    status
}

fn status_of(error: &SessionError) -> AtmStatus {
    match error {
        SessionError::Load(_) => AtmStatus::Load,
        SessionError::UnknownParameter(_)
        | SessionError::UnknownTrigger(_)
        | SessionError::UnknownLayer(_)
        | SessionError::UnknownStinger(_) => AtmStatus::NotFound,
        SessionError::Busy => AtmStatus::Busy,
        SessionError::Output(_) => AtmStatus::Output,
    }
}

fn guard(f: impl FnOnce() -> AtmStatus) -> AtmStatus {
    clear_error();
    catch_unwind(AssertUnwindSafe(f))
        .unwrap_or_else(|_| fail(AtmStatus::Panic, "内部エラー（パニック）が発生しました"))
}

fn guard_ptr<T>(f: impl FnOnce() -> *mut T) -> *mut T {
    clear_error();
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        set_error("内部エラー（パニック）が発生しました");
        std::ptr::null_mut()
    })
}

/// # Safety
/// `ptr` は NULL か、NUL 終端の文字列を指すこと。
unsafe fn str_arg<'a>(ptr: *const c_char, name: &str) -> Result<&'a str, AtmStatus> {
    if ptr.is_null() {
        return Err(fail(
            AtmStatus::InvalidArgument,
            format!("{name} が NULL です"),
        ));
    }
    // SAFETY: 呼び出し側が NUL 終端の文字列を渡す契約。
    unsafe { CStr::from_ptr(ptr) }.to_str().map_err(|_| {
        fail(
            AtmStatus::InvalidArgument,
            format!("{name} が UTF-8 ではありません"),
        )
    })
}

fn json_string(value: &impl Serialize) -> *mut c_char {
    match serde_json::to_string(value) {
        Ok(text) => CString::new(text).map_or(std::ptr::null_mut(), CString::into_raw),
        Err(e) => {
            set_error(format!("JSON へ変換できません: {e}"));
            std::ptr::null_mut()
        }
    }
}

/// # Safety
/// `session` は NULL か、[`atm_session_open`] が返した解放前のポインター。
unsafe fn session_mut<'a>(session: *mut Session) -> Result<&'a mut Session, AtmStatus> {
    // SAFETY: 呼び出し側の契約。同じセッションを複数スレッドから同時に呼ばないこと。
    unsafe { session.as_mut() }
        .ok_or_else(|| fail(AtmStatus::InvalidArgument, "session が NULL です"))
}

/// ABI の版（[`ABI_VERSION`]）。
#[unsafe(no_mangle)]
pub extern "C" fn atm_abi_version() -> u32 {
    ABI_VERSION
}

/// このスレッドで最後に失敗した理由。無ければ NULL。返り値は [`atm_string_free`] で解放する。
#[unsafe(no_mangle)]
pub extern "C" fn atm_last_error() -> *mut c_char {
    LAST_ERROR.with(|slot| {
        slot.borrow()
            .as_ref()
            .map_or(std::ptr::null_mut(), |s| s.clone().into_raw())
    })
}

/// このライブラリが返した文字列を解放する。NULL は無視する。
///
/// # Safety
/// `text` は NULL か、このライブラリが返した解放前の文字列。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_string_free(text: *mut c_char) {
    if !text.is_null() {
        // SAFETY: CString::into_raw で渡したポインターを 1 度だけ戻す契約。
        drop(unsafe { CString::from_raw(text) });
    }
}

/// `.improj` を検証し、結果を JSON で返す（素材は読まない）。
///
/// `{ "ok": bool, "error"?: string, "diagnostics": [{ "severity", "path", "message" }] }`
///
/// # Safety
/// `path` は NUL 終端の UTF-8 文字列。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_project_check(path: *const c_char) -> *mut c_char {
    guard_ptr(|| {
        // SAFETY: 呼び出し側の契約。
        let Ok(path) = (unsafe { str_arg(path, "path") }) else {
            return std::ptr::null_mut();
        };
        json_string(&session::check(Path::new(path)))
    })
}

/// プロジェクトと素材を読み込んで試聴セッションを作る。
///
/// # Safety
/// `path` は NUL 終端の UTF-8 文字列、`out` は書き込めるポインター。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_session_open(
    path: *const c_char,
    placeholder: u32,
    out: *mut *mut Session,
) -> AtmStatus {
    guard(|| {
        if out.is_null() {
            return fail(AtmStatus::InvalidArgument, "out が NULL です");
        }
        // SAFETY: 呼び出し側の契約。
        unsafe { *out = std::ptr::null_mut() };
        // SAFETY: 呼び出し側の契約。
        let path = match unsafe { str_arg(path, "path") } {
            Ok(p) => p,
            Err(status) => return status,
        };
        let policy = match placeholder {
            ATM_PLACEHOLDER_NEVER => PlaceholderPolicy::Never,
            ATM_PLACEHOLDER_MISSING => PlaceholderPolicy::Missing,
            ATM_PLACEHOLDER_ALWAYS => PlaceholderPolicy::Always,
            other => {
                return fail(
                    AtmStatus::InvalidArgument,
                    format!("placeholder の値 {other} は不正です"),
                );
            }
        };
        match Session::open(Path::new(path), policy) {
            Ok(session) => {
                // SAFETY: 上で NULL でないことを確認した。
                unsafe { *out = Box::into_raw(Box::new(session)) };
                AtmStatus::Ok
            }
            Err(e) => fail(status_of(&e), e.to_string()),
        }
    })
}

/// セッションを閉じる（再生中なら止める）。NULL は無視する。
///
/// # Safety
/// `session` は NULL か、[`atm_session_open`] が返した解放前のポインター。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_session_free(session: *mut Session) {
    if !session.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: Box::into_raw で渡したポインターを 1 度だけ戻す契約。
            drop(unsafe { Box::from_raw(session) });
        }));
    }
}

/// セッションの静的な情報（名前・テンポ・素材の読込結果・警告）を JSON で返す。
///
/// # Safety
/// `session` は有効なセッション。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_session_info(session: *mut Session) -> *mut c_char {
    guard_ptr(|| {
        // SAFETY: 呼び出し側の契約。
        match unsafe { session_mut(session) } {
            Ok(s) => json_string(s.info()),
            Err(_) => std::ptr::null_mut(),
        }
    })
}

/// パラメーターを設定する。範囲外の値は丸められる。
///
/// # Safety
/// `session` は有効なセッション、`id` は NUL 終端の UTF-8 文字列。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_session_set_parameter(
    session: *mut Session,
    id: *const c_char,
    value: f64,
) -> AtmStatus {
    guard(|| {
        // SAFETY: 呼び出し側の契約。
        let (s, id) = match unsafe { (session_mut(session), str_arg(id, "id")) } {
            (Ok(s), Ok(id)) => (s, id),
            (Err(status), _) | (_, Err(status)) => return status,
        };
        s.set_parameter(id, value)
            .map_or_else(|e| fail(status_of(&e), e.to_string()), |()| AtmStatus::Ok)
    })
}

fn position_arg(
    placed: u32,
    azimuth: f64,
    elevation: f64,
    distance: f64,
) -> Option<SpatialPosition> {
    (placed != 0)
        .then(|| SpatialPosition::clamped(azimuth as f32, elevation as f32, distance as f32))
}

/// レイヤーの空間配置を変える。鳴っている最中なら短いランプで移す。
/// `placed` が 0 なら配置を外す（素材のステレオのまま鳴らす）。方位角は度（0 が正面、左回りが正）、
/// 仰角は度（上が正）、距離はメートル。範囲外の値は丸められる。
///
/// # Safety
/// `session` は有効なセッション、`id` は NUL 終端の UTF-8 文字列。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_session_set_layer_position(
    session: *mut Session,
    id: *const c_char,
    placed: u32,
    azimuth: f64,
    elevation: f64,
    distance: f64,
) -> AtmStatus {
    guard(|| {
        // SAFETY: 呼び出し側の契約。
        let (s, id) = match unsafe { (session_mut(session), str_arg(id, "id")) } {
            (Ok(s), Ok(id)) => (s, id),
            (Err(status), _) | (_, Err(status)) => return status,
        };
        s.set_layer_position(id, position_arg(placed, azimuth, elevation, distance))
            .map_or_else(|e| fail(status_of(&e), e.to_string()), |()| AtmStatus::Ok)
    })
}

/// Stinger の空間配置を変える（次に鳴らすときから）。引数は [`atm_session_set_layer_position`] と同じ。
///
/// # Safety
/// `session` は有効なセッション、`id` は NUL 終端の UTF-8 文字列。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_session_set_stinger_position(
    session: *mut Session,
    id: *const c_char,
    placed: u32,
    azimuth: f64,
    elevation: f64,
    distance: f64,
) -> AtmStatus {
    guard(|| {
        // SAFETY: 呼び出し側の契約。
        let (s, id) = match unsafe { (session_mut(session), str_arg(id, "id")) } {
            (Ok(s), Ok(id)) => (s, id),
            (Err(status), _) | (_, Err(status)) => return status,
        };
        s.set_stinger_position(id, position_arg(placed, azimuth, elevation, distance))
            .map_or_else(|e| fail(status_of(&e), e.to_string()), |()| AtmStatus::Ok)
    })
}

/// Trigger を送る。
///
/// # Safety
/// `session` は有効なセッション、`id` は NUL 終端の UTF-8 文字列。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_session_trigger(
    session: *mut Session,
    id: *const c_char,
) -> AtmStatus {
    guard(|| {
        // SAFETY: 呼び出し側の契約。
        let (s, id) = match unsafe { (session_mut(session), str_arg(id, "id")) } {
            (Ok(s), Ok(id)) => (s, id),
            (Err(status), _) | (_, Err(status)) => return status,
        };
        s.trigger(id)
            .map_or_else(|e| fail(status_of(&e), e.to_string()), |()| AtmStatus::Ok)
    })
}

/// 出力機器を使わずに `frames` フレームを描画する（ステレオ・インターリーブ、`out` は `frames * 2` 個）。
///
/// # Safety
/// `session` は有効なセッション、`out` は `frames * 2` 個の f32 を書き込める領域。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_session_render(
    session: *mut Session,
    out: *mut f32,
    frames: usize,
) -> AtmStatus {
    guard(|| {
        // SAFETY: 呼び出し側の契約。
        let s = match unsafe { session_mut(session) } {
            Ok(s) => s,
            Err(status) => return status,
        };
        if frames == 0 {
            return AtmStatus::Ok;
        }
        if out.is_null() {
            return fail(AtmStatus::InvalidArgument, "out が NULL です");
        }
        // SAFETY: 呼び出し側が frames * 2 個の領域を渡す契約。
        let buffer = unsafe { std::slice::from_raw_parts_mut(out, frames * 2) };
        s.render(buffer)
            .map_or_else(|e| fail(status_of(&e), e.to_string()), |()| AtmStatus::Ok)
    })
}

/// 既定の出力機器で鳴らし始める（止めた位置から続ける）。
///
/// # Safety
/// `session` は有効なセッション。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_session_play(session: *mut Session) -> AtmStatus {
    guard(|| {
        // SAFETY: 呼び出し側の契約。
        match unsafe { session_mut(session) } {
            Ok(s) => s
                .play()
                .map_or_else(|e| fail(status_of(&e), e.to_string()), |()| AtmStatus::Ok),
            Err(status) => status,
        }
    })
}

/// 出力を止める（再生位置は保持する）。
///
/// # Safety
/// `session` は有効なセッション。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_session_stop(session: *mut Session) -> AtmStatus {
    guard(|| {
        // SAFETY: 呼び出し側の契約。
        match unsafe { session_mut(session) } {
            Ok(s) => {
                s.stop();
                AtmStatus::Ok
            }
            Err(status) => status,
        }
    })
}

/// 現在の再生状況と、前回の呼び出し以降に増えた遷移ログを JSON で返す。
///
/// # Safety
/// `session` は有効なセッション。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atm_session_poll(session: *mut Session) -> *mut c_char {
    guard_ptr(|| {
        // SAFETY: 呼び出し側の契約。
        match unsafe { session_mut(session) } {
            Ok(s) => json_string(&s.poll()),
            Err(_) => std::ptr::null_mut(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(text: *mut c_char) -> String {
        assert!(!text.is_null());
        // SAFETY: このライブラリが返した文字列。
        let owned = unsafe { CStr::from_ptr(text) }.to_str().unwrap().to_owned();
        // SAFETY: 同上。
        unsafe { atm_string_free(text) };
        owned
    }

    #[test]
    fn round_trip_through_the_c_abi() {
        let path = CString::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../samples/authoring/BossBattle/BossBattle.improj"
        ))
        .unwrap();
        // SAFETY: 試験内で有効な引数を渡す。
        unsafe {
            let check = take(atm_project_check(path.as_ptr()));
            assert!(check.contains("\"ok\":true"), "{check}");

            let mut session = std::ptr::null_mut();
            assert_eq!(
                atm_session_open(path.as_ptr(), ATM_PLACEHOLDER_ALWAYS, &mut session),
                AtmStatus::Ok
            );
            let info = take(atm_session_info(session));
            assert!(info.contains("\"sampleRate\":48000"), "{info}");

            let trigger = CString::new("boss_defeated").unwrap();
            let mut block = vec![0.0f32; 1_024];
            assert_eq!(
                atm_session_render(session, block.as_mut_ptr(), 512),
                AtmStatus::Ok
            );
            assert_eq!(
                atm_session_trigger(session, trigger.as_ptr()),
                AtmStatus::Ok
            );

            let missing = CString::new("nope").unwrap();
            assert_eq!(
                atm_session_trigger(session, missing.as_ptr()),
                AtmStatus::NotFound
            );
            let error = take(atm_last_error());
            assert!(error.contains("nope"), "{error}");

            let layer = CString::new("drums").unwrap();
            assert_eq!(
                atm_session_set_layer_position(session, layer.as_ptr(), 1, 45.0, 10.0, 2.0),
                AtmStatus::Ok
            );
            assert_eq!(
                atm_session_set_layer_position(session, layer.as_ptr(), 0, 0.0, 0.0, 0.0),
                AtmStatus::Ok
            );
            assert_eq!(
                atm_session_set_layer_position(session, missing.as_ptr(), 1, 0.0, 0.0, 1.0),
                AtmStatus::NotFound
            );
            let stinger = CString::new("victory").unwrap();
            assert_eq!(
                atm_session_set_stinger_position(session, stinger.as_ptr(), 1, -30.0, 0.0, 1.0),
                AtmStatus::Ok
            );

            let poll = take(atm_session_poll(session));
            assert!(poll.contains("\"transitionScheduled\""), "{poll}");
            atm_session_free(session);
        }
    }

    #[test]
    fn open_reports_errors() {
        let path = CString::new("does/not/exist.improj").unwrap();
        let mut session = std::ptr::null_mut();
        // SAFETY: 試験内で有効な引数を渡す。
        unsafe {
            assert_eq!(
                atm_session_open(path.as_ptr(), ATM_PLACEHOLDER_MISSING, &mut session),
                AtmStatus::Load
            );
            assert!(session.is_null());
            assert!(!take(atm_last_error()).is_empty());
            assert_eq!(
                atm_session_open(std::ptr::null(), 0, &mut session),
                AtmStatus::InvalidArgument
            );
        }
    }
}
