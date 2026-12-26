#ifndef NPGO_BRIDGE_H
#define NPGO_BRIDGE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/// One floating circular glass button; mirrors `RawGlassButton` in ios.rs.
typedef struct {
    uint32_t id;
    float x;
    float y;
    float width;
    float height;
    float alpha;
    int32_t badge;
    const char *symbol;
} NpgoGlassButton;

/// One floating glass segmented control; mirrors `RawGlassSegments` in ios.rs.
/// `labels` holds the segment titles joined with '\n'.
typedef struct {
    uint32_t id;
    float x;
    float y;
    float width;
    float height;
    float alpha;
    int32_t selected;
    const char *labels;
} NpgoGlassSegments;

/// One native switch; mirrors `RawGlassSwitch` in ios.rs.
typedef struct {
    uint32_t id;
    float x;
    float y;
    float width;
    float height;
    float alpha;
    int32_t on;
} NpgoGlassSwitch;

/// One native glass text / menu button; mirrors `RawGlassPill` in ios.rs. `menu` holds one entry
/// per line: "A\ttitle", "0\ttitle" / "1\ttitle" (a toggle off / on) and "-" (new group).
typedef struct {
    uint32_t id;
    float x;
    float y;
    float width;
    float height;
    float alpha;
    int32_t prominent;
    const char *label;
    const char *symbol;
    const char *menu;
} NpgoGlassPill;

/// One native slider; mirrors `RawGlassSlider` in ios.rs.
typedef struct {
    uint32_t id;
    float x;
    float y;
    float width;
    float height;
    float alpha;
    float min;
    float max;
    float value;
    float step;
} NpgoGlassSlider;

int32_t npgo_ios_main(void);
void npgo_applock_boot(void);
void npgo_cookies_prewarm(void);
void npgo_shortcuts_refresh(void);
void npgo_spotlight_refresh(void);

void npgo_ios_on_resumed(void);
void npgo_ios_on_nav_tap(int32_t index);
void npgo_ios_on_glass_tap(uint32_t id);
void npgo_ios_on_glass_segment(uint32_t id, int32_t index);
void npgo_ios_on_glass_switch(uint32_t id, int32_t on);
void npgo_ios_on_glass_menu(uint32_t id, int32_t index);
void npgo_ios_on_glass_slider(uint32_t id, float value);
void npgo_ios_on_swipe_back(int32_t phase, float progress, float velocity);
void npgo_ios_on_native_push(float progress);
void npgo_ios_on_native_settings_event(const char *key, const char *value);
void npgo_ios_on_insets_or_theme_changed(void);
void npgo_ios_on_open_url(const char *uri);
void npgo_ios_on_leave_plan(const char *json);
void npgo_ios_on_sso_callback(const char *uri, const char *cookies);
void npgo_ios_on_web_session(const char *cookies, const char *url, const char *name);
void npgo_ios_on_sso_cancelled(void);
void npgo_ios_on_splash_gif_changed(void);
void npgo_ios_on_profile_picture_changed(void);
void npgo_ios_on_mc_picked(int64_t ticket, int32_t status, const char *name, const uint8_t *bytes, size_t len);
void npgo_ios_on_mc_saved(int64_t ticket, int32_t status);

char *npgo_ios_scan_frame(
    const uint8_t *luma_ptr,
    size_t luma_len,
    int32_t width,
    int32_t height,
    int32_t row_stride,
    int32_t roi_left,
    int32_t roi_top,
    int32_t roi_width,
    int32_t roi_height,
    bool thorough,
    bool magnified,
    bool enhanced,
    float *out_location,
    size_t out_location_len
);

void npgo_ios_free_rust_string(char *ptr);

#ifdef __cplusplus
}
#endif

#endif
