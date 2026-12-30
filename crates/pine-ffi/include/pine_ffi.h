#ifndef PINE_FFI_H
#define PINE_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define PINE_FFI_ABI_VERSION 12

#define PINE_FFI_OK 0
#define PINE_FFI_ERROR_INVALID_ARGUMENT 1
#define PINE_FFI_ERROR_INVALID_UTF8 2
#define PINE_FFI_ERROR_PANIC 3
#define PINE_FFI_ERROR_LAYOUT 4
#define PINE_FFI_ERROR_BUFFER_TOO_SMALL 5
#define PINE_FFI_ERROR_OVERFLOW 6
#define PINE_FFI_ERROR_EPUB_IO 7
#define PINE_FFI_ERROR_EPUB_INVALID 8
#define PINE_FFI_ERROR_EPUB_UNSUPPORTED 9
#define PINE_FFI_ERROR_EPUB_ENCRYPTED 10
#define PINE_FFI_ERROR_EPUB_TOO_LARGE 11
#define PINE_FFI_ERROR_EPUB_NOT_FOUND 12

#define PINE_ACTION_NONE 0
#define PINE_ACTION_LINK 1
#define PINE_ACTION_NOTE 2

#define PINE_SOURCE_FORMAT_PLAIN_TEXT 0
#define PINE_SOURCE_FORMAT_MARKDOWN 1
#define PINE_SOURCE_FORMAT_XHTML 2

#define PINE_WRITING_MODE_HORIZONTAL_TB 0
#define PINE_WRITING_MODE_VERTICAL_RL 1

#define PINE_SCROLL_DIRECTION_FORWARD 0
#define PINE_SCROLL_DIRECTION_BACKWARD 1

#define PINE_VISUAL_KIND_EMPHASIS_MARK 1
#define PINE_VISUAL_KIND_RULE 2
#define PINE_VISUAL_KIND_UNDERLINE 3

#define PINE_INLINE_ATOM_TATE_CHU_YOKO 1
#define PINE_INLINE_ATOM_NOTE_REF 2
#define PINE_INLINE_ATOM_LIST_MARKER 3

#define PINE_ACCESSIBILITY_ROLE_TEXT 1
#define PINE_ACCESSIBILITY_ROLE_LINK 2
#define PINE_ACCESSIBILITY_ROLE_IMAGE 3
#define PINE_ACCESSIBILITY_ROLE_NOTE 4

#define PINE_HIT_KIND_TEXT 1
#define PINE_HIT_KIND_LINK 2
#define PINE_HIT_KIND_NOTE 3
#define PINE_HIT_KIND_IMAGE 4

typedef struct PineFfiBuffer {
  uint8_t *ptr;
  size_t len;
} PineFfiBuffer;

typedef struct PineShapeRunRequest {
  const uint8_t *text_ptr;
  size_t text_len;
  size_t char_count;
  size_t glyph_capacity;
  const uint8_t *font_family_ptr;
  size_t font_family_len;
  float font_size;
  uint16_t font_weight;
  float line_height;
  uint32_t writing_mode;
  /* True if the paragraph asks for palt (horizontal) or vpal (vertical). */
  bool proportional;
} PineShapeRunRequest;

typedef struct PineGlyphMetrics {
  uint32_t id;
  float advance;
  float x_offset;
  float y_offset;
  uint32_t cluster;
  /* Space that palt / vpal removes before and after the glyph, in the same unit
   * as advance. Keep advance untrimmed: Pine draws the glyph in its original
   * cell and moves the cell. Set both to zero if proportional is false or the
   * font has no such data. */
  float trim_start;
  float trim_end;
} PineGlyphMetrics;

typedef struct PineFontTables {
  const uint8_t *gpos_ptr;
  size_t gpos_len;
  const uint8_t *gsub_ptr;
  size_t gsub_len;
  uint16_t units_per_em;
} PineFontTables;

/* In ems. Multiply by the font size for PineGlyphMetrics. */
typedef struct PineProportionalTrim {
  float start;
  float end;
} PineProportionalTrim;

typedef size_t (*PineShapeRunFn)(PineShapeRunRequest request,
                                 PineGlyphMetrics *glyphs_ptr,
                                 size_t glyphs_capacity,
                                 void *user_data);

typedef struct PineHostShaper {
  PineShapeRunFn shape_run;
  void *user_data;
} PineHostShaper;

typedef struct PineTextRunRecord {
  uint32_t chunk_id;
  uint32_t section_id;
  uint32_t source_start;
  uint32_t source_end;
  size_t text_offset;
  size_t text_len;
  size_t font_family_offset;
  size_t font_family_len;
  float x;
  float y;
  float width;
  float height;
  float baseline;
  float font_size;
  uint16_t font_weight;
  float line_height;
  uint32_t color_rgba;
  uint32_t writing_mode;
} PineTextRunRecord;

typedef struct PineTextRunLayout {
  PineTextRunRecord *runs;
  size_t len;
  uint8_t *text_ptr;
  size_t text_len;
  uint8_t *font_family_ptr;
  size_t font_family_len;
  uint32_t error_code;
} PineTextRunLayout;

typedef struct PineChunkRecord {
  uint32_t chunk_id;
  uint32_t section_id;
  uint32_t source_start;
  uint32_t source_end;
  float x;
  float y;
  float width;
  float height;
} PineChunkRecord;

typedef struct PineChunkLayout {
  PineChunkRecord *records;
  size_t len;
  uint32_t error_code;
} PineChunkLayout;

typedef struct PineChunkPayloadRecord {
  uint32_t section_id;
  uint32_t chunk_id;
  size_t text_run_offset;
  size_t text_run_len;
  size_t image_offset;
  size_t image_len;
  size_t ruby_offset;
  size_t ruby_len;
  size_t visual_offset;
  size_t visual_len;
  size_t inline_atom_offset;
  size_t inline_atom_len;
  size_t accessibility_offset;
  size_t accessibility_len;
  size_t hit_region_offset;
  size_t hit_region_len;
} PineChunkPayloadRecord;

typedef struct PineChunkPayloadLayout {
  PineChunkPayloadRecord *records;
  size_t len;
  uint32_t error_code;
} PineChunkPayloadLayout;

typedef struct PineVisibleChunkRecord {
  uint32_t chunk_id;
  uint32_t section_id;
  size_t chunk_index;
  uint32_t source_start;
  uint32_t source_end;
  float x;
  float y;
  float width;
  float height;
} PineVisibleChunkRecord;

typedef struct PineVisibleChunkLayout {
  PineVisibleChunkRecord *records;
  size_t len;
  uint32_t error_code;
} PineVisibleChunkLayout;

typedef struct PineLayoutTaskRecord {
  uint32_t section_id;
  uint32_t chunk_id;
  uint32_t priority;
  uint32_t distance;
  uint32_t order;
} PineLayoutTaskRecord;

typedef struct PineLayoutTaskLayout {
  PineLayoutTaskRecord *records;
  size_t len;
  uint32_t error_code;
} PineLayoutTaskLayout;

typedef struct PineImageRecord {
  uint32_t chunk_id;
  uint32_t section_id;
  uint32_t asset_id;
  uint32_t source_start;
  uint32_t source_end;
  float x;
  float y;
  float width;
  float height;
  float intrinsic_width;
  float intrinsic_height;
} PineImageRecord;

typedef struct PineImageLayout {
  PineImageRecord *images;
  size_t len;
  uint32_t error_code;
} PineImageLayout;

typedef struct PineRubyRecord {
  uint32_t chunk_id;
  uint32_t section_id;
  uint32_t source_start;
  uint32_t source_end;
  float base_x;
  float base_y;
  float base_width;
  float base_height;
  float ruby_x;
  float ruby_y;
  float ruby_width;
  float ruby_height;
  size_t font_family_offset;
  size_t font_family_len;
  float font_size;
  uint16_t font_weight;
  float line_height;
  uint32_t color_rgba;
  uint32_t writing_mode;
  size_t text_offset;
  size_t text_len;
} PineRubyRecord;

typedef struct PineRubyLayout {
  PineRubyRecord *records;
  size_t len;
  uint8_t *text_ptr;
  size_t text_len;
  uint8_t *font_family_ptr;
  size_t font_family_len;
  uint32_t error_code;
} PineRubyLayout;

typedef struct PineVisualRecord {
  uint32_t chunk_id;
  uint32_t section_id;
  uint32_t kind;
  uint32_t source_start;
  uint32_t source_end;
  float x;
  float y;
  float width;
  float height;
} PineVisualRecord;

typedef struct PineVisualLayout {
  PineVisualRecord *records;
  size_t len;
  uint32_t error_code;
} PineVisualLayout;

typedef struct PineInlineAtomRecord {
  uint32_t chunk_id;
  uint32_t section_id;
  uint32_t kind;
  uint32_t source_start;
  uint32_t source_end;
  float x;
  float y;
  float width;
  float height;
  size_t font_family_offset;
  size_t font_family_len;
  float font_size;
  uint16_t font_weight;
  float line_height;
  uint32_t color_rgba;
  uint32_t writing_mode;
  size_t text_offset;
  size_t text_len;
} PineInlineAtomRecord;

typedef struct PineInlineAtomLayout {
  PineInlineAtomRecord *records;
  size_t len;
  uint8_t *text_ptr;
  size_t text_len;
  uint8_t *font_family_ptr;
  size_t font_family_len;
  uint32_t error_code;
} PineInlineAtomLayout;

typedef struct PineSelectionFragment {
  uint32_t source_start;
  uint32_t source_end;
  float x;
  float y;
  float width;
  float height;
} PineSelectionFragment;

typedef struct PineSelectionLayout {
  PineSelectionFragment *fragments;
  size_t len;
  uint32_t error_code;
} PineSelectionLayout;

typedef struct PineAccessibilityRecord {
  uint32_t chunk_id;
  uint32_t section_id;
  uint32_t range_index;
  uint32_t rect_index;
  uint32_t role;
  uint32_t source_start;
  uint32_t source_end;
  float x;
  float y;
  float width;
  float height;
  size_t label_offset;
  size_t label_len;
  uint64_t action_id;
  uint32_t action_kind;
  size_t action_offset;
  size_t action_len;
} PineAccessibilityRecord;

typedef struct PineAccessibilityLayout {
  PineAccessibilityRecord *records;
  size_t len;
  uint8_t *label_ptr;
  size_t label_len;
  uint32_t error_code;
  uint8_t *action_ptr;
  size_t action_len;
} PineAccessibilityLayout;

typedef struct PineHitRegionRecord {
  uint32_t chunk_id;
  uint32_t section_id;
  uint32_t region_index;
  uint32_t rect_index;
  uint32_t kind;
  uint32_t source_start;
  uint32_t source_end;
  float x;
  float y;
  float width;
  float height;
  uint64_t action_id;
  uint32_t action_kind;
  size_t action_offset;
  size_t action_len;
} PineHitRegionRecord;

typedef struct PineHitRegionLayout {
  PineHitRegionRecord *records;
  size_t len;
  uint32_t error_code;
  uint8_t *action_ptr;
  size_t action_len;
} PineHitRegionLayout;

typedef struct PineNativeLayout {
  uint64_t document_version;
  float viewport_width;
  float viewport_height;
  PineChunkLayout chunks;
  PineChunkPayloadLayout chunk_payloads;
  PineTextRunLayout text_runs;
  PineImageLayout images;
  PineRubyLayout ruby;
  PineVisualLayout visuals;
  PineInlineAtomLayout inline_atoms;
  PineAccessibilityLayout accessibility;
  PineHitRegionLayout hit_regions;
  uint32_t error_code;
} PineNativeLayout;

uint32_t pine_ffi_abi_version(void);

#define PINE_VERTICAL_UPRIGHT 0
#define PINE_VERTICAL_ROTATED 1
#define PINE_VERTICAL_CORNER 2

typedef struct {
    uint32_t end_utf16;
    uint32_t form;
} PineVerticalSegment;

typedef struct {
    float advance;
    float ink_x;
    float ink_y;
    float ink_width;
    float ink_height;
} PineVerticalMetric;

typedef struct {
    float start_y;
    float end_y;
    float offset_x;
    float offset_y;
} PineVerticalPlacement;

/* Disjoint caller buffers. Allocate len segments for len UTF-16 units.
 * count receives the number written. Unpaired surrogates are invalid. */
uint32_t pine_vertical_segments(const uint16_t *text, size_t len,
                                PineVerticalSegment *output, size_t *count);

/* One metric and one output per segment. For CORNER, report the ink center
 * relative to the draw origin (y down) and its dimensions. Otherwise set
 * all ink fields to zero. Apply offsets relative to the cell center. */
uint32_t pine_vertical_positions(const PineVerticalMetric *metrics, size_t len,
                                 float height, float em, PineVerticalPlacement *output);

PineFfiBuffer pine_layout_source_json(uint32_t format,
                                      const uint8_t *content_ptr,
                                      size_t content_len,
                                      float viewport_width,
                                      float viewport_height);

PineFfiBuffer pine_layout_source_json_with_shaper(uint32_t format,
                                                  const uint8_t *content_ptr,
                                                  size_t content_len,
                                                  float viewport_width,
                                                  float viewport_height,
                                                  PineHostShaper host_shaper);

PineTextRunLayout pine_layout_text_runs_with_shaper(uint32_t format,
                                                    const uint8_t *content_ptr,
                                                    size_t content_len,
                                                    float viewport_width,
                                                    float viewport_height,
                                                    PineHostShaper host_shaper);

PineChunkLayout pine_layout_chunks_with_shaper(uint32_t format,
                                               const uint8_t *content_ptr,
                                               size_t content_len,
                                               float viewport_width,
                                               float viewport_height,
                                               PineHostShaper host_shaper);

PineVisibleChunkLayout pine_visible_chunks_from_records(const PineChunkRecord *chunks_ptr,
                                                        size_t chunks_len,
                                                        float viewport_x,
                                                        float viewport_y,
                                                        float viewport_width,
                                                        float viewport_height);

uint32_t pine_visible_chunks_write_records(const PineChunkRecord *chunks_ptr,
                                           size_t chunks_len,
                                           float viewport_x,
                                           float viewport_y,
                                           float viewport_width,
                                           float viewport_height,
                                           PineVisibleChunkRecord *records_out,
                                           size_t records_capacity,
                                           size_t *records_len_out);

PineLayoutTaskLayout pine_schedule_chunks_from_records(const PineChunkRecord *chunks_ptr,
                                                       size_t chunks_len,
                                                       uint32_t current_section_id,
                                                       uint32_t current_chunk_id,
                                                       uint32_t near_chunk_radius,
                                                       uint32_t scroll_direction);

uint32_t pine_schedule_chunks_write_records(const PineChunkRecord *chunks_ptr,
                                            size_t chunks_len,
                                            uint32_t current_section_id,
                                            uint32_t current_chunk_id,
                                            uint32_t near_chunk_radius,
                                            uint32_t scroll_direction,
                                            PineLayoutTaskRecord *records_out,
                                            size_t records_capacity,
                                            size_t *records_len_out);

PineImageLayout pine_layout_images_with_shaper(uint32_t format,
                                               const uint8_t *content_ptr,
                                               size_t content_len,
                                               float viewport_width,
                                               float viewport_height,
                                               PineHostShaper host_shaper);

PineRubyLayout pine_layout_ruby_with_shaper(uint32_t format,
                                            const uint8_t *content_ptr,
                                            size_t content_len,
                                            float viewport_width,
                                            float viewport_height,
                                            PineHostShaper host_shaper);

PineVisualLayout pine_layout_visuals_with_shaper(uint32_t format,
                                                 const uint8_t *content_ptr,
                                                 size_t content_len,
                                                 float viewport_width,
                                                 float viewport_height,
                                                 PineHostShaper host_shaper);

PineInlineAtomLayout pine_layout_inline_atoms_with_shaper(uint32_t format,
                                                          const uint8_t *content_ptr,
                                                          size_t content_len,
                                                          float viewport_width,
                                                          float viewport_height,
                                                          PineHostShaper host_shaper);

PineSelectionLayout pine_layout_selection_fragments_with_shaper(uint32_t format,
                                                                const uint8_t *content_ptr,
                                                                size_t content_len,
                                                                float viewport_width,
                                                                float viewport_height,
                                                                uint32_t selection_start,
                                                                uint32_t selection_end,
                                                                PineHostShaper host_shaper);

PineAccessibilityLayout pine_layout_accessibility_with_shaper(uint32_t format,
                                                              const uint8_t *content_ptr,
                                                              size_t content_len,
                                                              float viewport_width,
                                                              float viewport_height,
                                                              PineHostShaper host_shaper);

PineHitRegionLayout pine_layout_hit_regions_with_shaper(uint32_t format,
                                                        const uint8_t *content_ptr,
                                                        size_t content_len,
                                                        float viewport_width,
                                                        float viewport_height,
                                                        PineHostShaper host_shaper);

PineNativeLayout pine_layout_native_with_shaper(uint32_t format,
                                                const uint8_t *content_ptr,
                                                size_t content_len,
                                                float viewport_width,
                                                float viewport_height,
                                                PineHostShaper host_shaper);

/* Page numbers and chapter indexes start at 0. */
typedef struct PinePageRecord {
  uint32_t source_start;
  uint32_t source_end;
} PinePageRecord;

typedef struct PinePageLayout {
  PinePageRecord *records;
  size_t len;
  uint32_t writing_mode;
  uint32_t error_code;
} PinePageLayout;

typedef struct PineBookIndex PineBookIndex;

typedef struct PineBookPage {
  size_t chapter;
  size_t chapter_page;
  uint32_t source_start;
  uint32_t source_end;
  uint32_t writing_mode;
} PineBookPage;

/* left and right are screen sides. A number is valid only if its flag is set. */
typedef struct PineBookSpread {
  size_t left;
  size_t right;
  bool has_left;
  bool has_right;
} PineBookSpread;

/* Finds the page boundaries of one chapter. The shaper is only called on the
 * calling thread and is not kept after return, so different chapters may be
 * laid out on different threads. Free the result with pine_page_layout_free. */
PinePageLayout pine_layout_pages_with_shaper(uint32_t format,
                                             const uint8_t *content_ptr,
                                             size_t content_len,
                                             float viewport_width,
                                             float viewport_height,
                                             PineHostShaper host_shaper);

void pine_page_layout_free(PinePageLayout layout);

/* A book holds page ranges only. Do not call set_chapter or free while another
 * thread uses the same book. Free it once; null is ignored. */
PineBookIndex *pine_book_new(void);

void pine_book_free(PineBookIndex *book);

/* Replaces a chapter, or appends one if chapter equals the current count.
 * Copies the records; the caller still frees layout. A failed layout is
 * rejected and any error leaves the book unchanged. */
uint32_t pine_book_set_chapter(PineBookIndex *book, size_t chapter, PinePageLayout layout);

uint32_t pine_book_page_count(const PineBookIndex *book, size_t *count);

/* These return PINE_FFI_ERROR_INVALID_ARGUMENT and leave the output unchanged
 * if no such page exists. A chapter without content has no page. */
uint32_t pine_book_page(const PineBookIndex *book, size_t page, PineBookPage *output);

uint32_t pine_book_page_at(const PineBookIndex *book,
                           size_t chapter,
                           uint32_t source_offset,
                           size_t *page);

uint32_t pine_book_spread(const PineBookIndex *book,
                          size_t page,
                          bool right_bound,
                          PineBookSpread *output);

/* An open EPUB 3. Reads may run concurrently on several threads; free it once,
 * after they finish. Null is ignored by free. Files are read on request and never
 * extracted to disk or fetched from the network. */
typedef struct PineEpub PineEpub;

/* path is UTF-8. The file stays open until free and must not be modified. */
uint32_t pine_epub_open_path(const uint8_t *path, size_t path_len, PineEpub **output);

/* Copies the bytes. */
uint32_t pine_epub_open_bytes(const uint8_t *data, size_t data_len, PineEpub **output);

void pine_epub_free(PineEpub *epub);

/* The following write a buffer that the caller frees with pine_ffi_buffer_free.
 * On error the output is unchanged. Paths are UTF-8, relative to the book root,
 * and must match a path returned by pine_epub_package or pine_epub_chapter. */

/* JSON: metadata, spine, page_progression, toc and cover. */
uint32_t pine_epub_package(const PineEpub *epub, PineFfiBuffer *output);

/* JSON: xhtml, images indexed by asset id, and anchors (id to source offset).
 * xhtml is self-contained and can be passed to the layout functions. */
uint32_t pine_epub_chapter(const PineEpub *epub,
                           const uint8_t *path,
                           size_t path_len,
                           PineFfiBuffer *output);

/* The bytes of one file, such as an image. */
uint32_t pine_epub_resource(const PineEpub *epub,
                            const uint8_t *path,
                            size_t path_len,
                            PineFfiBuffer *output);

/* Finds the tables in a whole ttf, otf or ttc file. The result points into file. */
uint32_t pine_font_tables(const uint8_t *file, size_t len, uint32_t index,
                          PineFontTables *output);

/* Reads palt, or vpal if vertical is true, for each glyph of the font. Pass the
 * glyph ids of horizontal text: vertical forms are looked up here. For glyphs
 * drawn rotated in vertical text, pass false. Missing tables may be null. */
uint32_t pine_proportional_trims(PineFontTables tables, bool vertical,
                                 const uint32_t *glyphs, size_t len,
                                 PineProportionalTrim *output);

void pine_ffi_buffer_free(PineFfiBuffer buffer);

void pine_text_run_layout_free(PineTextRunLayout layout);

void pine_chunk_layout_free(PineChunkLayout layout);

void pine_chunk_payload_layout_free(PineChunkPayloadLayout layout);

void pine_visible_chunk_layout_free(PineVisibleChunkLayout layout);

void pine_layout_task_layout_free(PineLayoutTaskLayout layout);

void pine_image_layout_free(PineImageLayout layout);

void pine_ruby_layout_free(PineRubyLayout layout);

void pine_visual_layout_free(PineVisualLayout layout);

void pine_inline_atom_layout_free(PineInlineAtomLayout layout);

void pine_selection_layout_free(PineSelectionLayout layout);

void pine_accessibility_layout_free(PineAccessibilityLayout layout);

void pine_hit_region_layout_free(PineHitRegionLayout layout);

void pine_native_layout_free(PineNativeLayout layout);

#ifdef __cplusplus
}
#endif

#endif
