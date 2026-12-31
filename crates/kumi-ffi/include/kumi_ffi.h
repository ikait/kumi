#ifndef KUMI_FFI_H
#define KUMI_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define KUMI_FFI_ABI_VERSION 12

#define KUMI_FFI_OK 0
#define KUMI_FFI_ERROR_INVALID_ARGUMENT 1
#define KUMI_FFI_ERROR_INVALID_UTF8 2
#define KUMI_FFI_ERROR_PANIC 3
#define KUMI_FFI_ERROR_LAYOUT 4
#define KUMI_FFI_ERROR_BUFFER_TOO_SMALL 5
#define KUMI_FFI_ERROR_OVERFLOW 6
#define KUMI_FFI_ERROR_EPUB_IO 7
#define KUMI_FFI_ERROR_EPUB_INVALID 8
#define KUMI_FFI_ERROR_EPUB_UNSUPPORTED 9
#define KUMI_FFI_ERROR_EPUB_ENCRYPTED 10
#define KUMI_FFI_ERROR_EPUB_TOO_LARGE 11
#define KUMI_FFI_ERROR_EPUB_NOT_FOUND 12

#define KUMI_ACTION_NONE 0
#define KUMI_ACTION_LINK 1
#define KUMI_ACTION_NOTE 2

#define KUMI_SOURCE_FORMAT_PLAIN_TEXT 0
#define KUMI_SOURCE_FORMAT_MARKDOWN 1
#define KUMI_SOURCE_FORMAT_XHTML 2

#define KUMI_WRITING_MODE_HORIZONTAL_TB 0
#define KUMI_WRITING_MODE_VERTICAL_RL 1

#define KUMI_SCROLL_DIRECTION_FORWARD 0
#define KUMI_SCROLL_DIRECTION_BACKWARD 1

#define KUMI_VISUAL_KIND_EMPHASIS_MARK 1
#define KUMI_VISUAL_KIND_RULE 2
#define KUMI_VISUAL_KIND_UNDERLINE 3

#define KUMI_INLINE_ATOM_TATE_CHU_YOKO 1
#define KUMI_INLINE_ATOM_NOTE_REF 2
#define KUMI_INLINE_ATOM_LIST_MARKER 3

#define KUMI_ACCESSIBILITY_ROLE_TEXT 1
#define KUMI_ACCESSIBILITY_ROLE_LINK 2
#define KUMI_ACCESSIBILITY_ROLE_IMAGE 3
#define KUMI_ACCESSIBILITY_ROLE_NOTE 4

#define KUMI_HIT_KIND_TEXT 1
#define KUMI_HIT_KIND_LINK 2
#define KUMI_HIT_KIND_NOTE 3
#define KUMI_HIT_KIND_IMAGE 4

typedef struct KumiFfiBuffer {
  uint8_t *ptr;
  size_t len;
} KumiFfiBuffer;

typedef struct KumiShapeRunRequest {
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
} KumiShapeRunRequest;

typedef struct KumiGlyphMetrics {
  uint32_t id;
  float advance;
  float x_offset;
  float y_offset;
  uint32_t cluster;
  /* Space that palt / vpal removes before and after the glyph, in the same unit
   * as advance. Keep advance untrimmed: Kumi draws the glyph in its original
   * cell and moves the cell. Set both to zero if proportional is false or the
   * font has no such data. */
  float trim_start;
  float trim_end;
} KumiGlyphMetrics;

typedef struct KumiFontTables {
  const uint8_t *gpos_ptr;
  size_t gpos_len;
  const uint8_t *gsub_ptr;
  size_t gsub_len;
  uint16_t units_per_em;
} KumiFontTables;

/* In ems. Multiply by the font size for KumiGlyphMetrics. */
typedef struct KumiProportionalTrim {
  float start;
  float end;
} KumiProportionalTrim;

typedef size_t (*KumiShapeRunFn)(KumiShapeRunRequest request,
                                 KumiGlyphMetrics *glyphs_ptr,
                                 size_t glyphs_capacity,
                                 void *user_data);

typedef struct KumiHostShaper {
  KumiShapeRunFn shape_run;
  void *user_data;
} KumiHostShaper;

typedef struct KumiTextRunRecord {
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
} KumiTextRunRecord;

typedef struct KumiTextRunLayout {
  KumiTextRunRecord *runs;
  size_t len;
  uint8_t *text_ptr;
  size_t text_len;
  uint8_t *font_family_ptr;
  size_t font_family_len;
  uint32_t error_code;
} KumiTextRunLayout;

typedef struct KumiChunkRecord {
  uint32_t chunk_id;
  uint32_t section_id;
  uint32_t source_start;
  uint32_t source_end;
  float x;
  float y;
  float width;
  float height;
} KumiChunkRecord;

typedef struct KumiChunkLayout {
  KumiChunkRecord *records;
  size_t len;
  uint32_t error_code;
} KumiChunkLayout;

typedef struct KumiChunkPayloadRecord {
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
} KumiChunkPayloadRecord;

typedef struct KumiChunkPayloadLayout {
  KumiChunkPayloadRecord *records;
  size_t len;
  uint32_t error_code;
} KumiChunkPayloadLayout;

typedef struct KumiVisibleChunkRecord {
  uint32_t chunk_id;
  uint32_t section_id;
  size_t chunk_index;
  uint32_t source_start;
  uint32_t source_end;
  float x;
  float y;
  float width;
  float height;
} KumiVisibleChunkRecord;

typedef struct KumiVisibleChunkLayout {
  KumiVisibleChunkRecord *records;
  size_t len;
  uint32_t error_code;
} KumiVisibleChunkLayout;

typedef struct KumiLayoutTaskRecord {
  uint32_t section_id;
  uint32_t chunk_id;
  uint32_t priority;
  uint32_t distance;
  uint32_t order;
} KumiLayoutTaskRecord;

typedef struct KumiLayoutTaskLayout {
  KumiLayoutTaskRecord *records;
  size_t len;
  uint32_t error_code;
} KumiLayoutTaskLayout;

typedef struct KumiImageRecord {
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
} KumiImageRecord;

typedef struct KumiImageLayout {
  KumiImageRecord *images;
  size_t len;
  uint32_t error_code;
} KumiImageLayout;

typedef struct KumiRubyRecord {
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
} KumiRubyRecord;

typedef struct KumiRubyLayout {
  KumiRubyRecord *records;
  size_t len;
  uint8_t *text_ptr;
  size_t text_len;
  uint8_t *font_family_ptr;
  size_t font_family_len;
  uint32_t error_code;
} KumiRubyLayout;

typedef struct KumiVisualRecord {
  uint32_t chunk_id;
  uint32_t section_id;
  uint32_t kind;
  uint32_t source_start;
  uint32_t source_end;
  float x;
  float y;
  float width;
  float height;
} KumiVisualRecord;

typedef struct KumiVisualLayout {
  KumiVisualRecord *records;
  size_t len;
  uint32_t error_code;
} KumiVisualLayout;

typedef struct KumiInlineAtomRecord {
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
} KumiInlineAtomRecord;

typedef struct KumiInlineAtomLayout {
  KumiInlineAtomRecord *records;
  size_t len;
  uint8_t *text_ptr;
  size_t text_len;
  uint8_t *font_family_ptr;
  size_t font_family_len;
  uint32_t error_code;
} KumiInlineAtomLayout;

typedef struct KumiSelectionFragment {
  uint32_t source_start;
  uint32_t source_end;
  float x;
  float y;
  float width;
  float height;
} KumiSelectionFragment;

typedef struct KumiSelectionLayout {
  KumiSelectionFragment *fragments;
  size_t len;
  uint32_t error_code;
} KumiSelectionLayout;

typedef struct KumiAccessibilityRecord {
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
} KumiAccessibilityRecord;

typedef struct KumiAccessibilityLayout {
  KumiAccessibilityRecord *records;
  size_t len;
  uint8_t *label_ptr;
  size_t label_len;
  uint32_t error_code;
  uint8_t *action_ptr;
  size_t action_len;
} KumiAccessibilityLayout;

typedef struct KumiHitRegionRecord {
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
} KumiHitRegionRecord;

typedef struct KumiHitRegionLayout {
  KumiHitRegionRecord *records;
  size_t len;
  uint32_t error_code;
  uint8_t *action_ptr;
  size_t action_len;
} KumiHitRegionLayout;

typedef struct KumiNativeLayout {
  uint64_t document_version;
  float viewport_width;
  float viewport_height;
  KumiChunkLayout chunks;
  KumiChunkPayloadLayout chunk_payloads;
  KumiTextRunLayout text_runs;
  KumiImageLayout images;
  KumiRubyLayout ruby;
  KumiVisualLayout visuals;
  KumiInlineAtomLayout inline_atoms;
  KumiAccessibilityLayout accessibility;
  KumiHitRegionLayout hit_regions;
  uint32_t error_code;
} KumiNativeLayout;

uint32_t kumi_ffi_abi_version(void);

#define KUMI_VERTICAL_UPRIGHT 0
#define KUMI_VERTICAL_ROTATED 1
#define KUMI_VERTICAL_CORNER 2

typedef struct {
    uint32_t end_utf16;
    uint32_t form;
} KumiVerticalSegment;

typedef struct {
    float advance;
    float ink_x;
    float ink_y;
    float ink_width;
    float ink_height;
} KumiVerticalMetric;

typedef struct {
    float start_y;
    float end_y;
    float offset_x;
    float offset_y;
} KumiVerticalPlacement;

/* Disjoint caller buffers. Allocate len segments for len UTF-16 units.
 * count receives the number written. Unpaired surrogates are invalid. */
uint32_t kumi_vertical_segments(const uint16_t *text, size_t len,
                                KumiVerticalSegment *output, size_t *count);

/* One metric and one output per segment. For CORNER, report the ink center
 * relative to the draw origin (y down) and its dimensions. Otherwise set
 * all ink fields to zero. Apply offsets relative to the cell center. */
uint32_t kumi_vertical_positions(const KumiVerticalMetric *metrics, size_t len,
                                 float height, float em, KumiVerticalPlacement *output);

KumiFfiBuffer kumi_layout_source_json(uint32_t format,
                                      const uint8_t *content_ptr,
                                      size_t content_len,
                                      float viewport_width,
                                      float viewport_height);

KumiFfiBuffer kumi_layout_source_json_with_shaper(uint32_t format,
                                                  const uint8_t *content_ptr,
                                                  size_t content_len,
                                                  float viewport_width,
                                                  float viewport_height,
                                                  KumiHostShaper host_shaper);

KumiTextRunLayout kumi_layout_text_runs_with_shaper(uint32_t format,
                                                    const uint8_t *content_ptr,
                                                    size_t content_len,
                                                    float viewport_width,
                                                    float viewport_height,
                                                    KumiHostShaper host_shaper);

KumiChunkLayout kumi_layout_chunks_with_shaper(uint32_t format,
                                               const uint8_t *content_ptr,
                                               size_t content_len,
                                               float viewport_width,
                                               float viewport_height,
                                               KumiHostShaper host_shaper);

KumiVisibleChunkLayout kumi_visible_chunks_from_records(const KumiChunkRecord *chunks_ptr,
                                                        size_t chunks_len,
                                                        float viewport_x,
                                                        float viewport_y,
                                                        float viewport_width,
                                                        float viewport_height);

uint32_t kumi_visible_chunks_write_records(const KumiChunkRecord *chunks_ptr,
                                           size_t chunks_len,
                                           float viewport_x,
                                           float viewport_y,
                                           float viewport_width,
                                           float viewport_height,
                                           KumiVisibleChunkRecord *records_out,
                                           size_t records_capacity,
                                           size_t *records_len_out);

KumiLayoutTaskLayout kumi_schedule_chunks_from_records(const KumiChunkRecord *chunks_ptr,
                                                       size_t chunks_len,
                                                       uint32_t current_section_id,
                                                       uint32_t current_chunk_id,
                                                       uint32_t near_chunk_radius,
                                                       uint32_t scroll_direction);

uint32_t kumi_schedule_chunks_write_records(const KumiChunkRecord *chunks_ptr,
                                            size_t chunks_len,
                                            uint32_t current_section_id,
                                            uint32_t current_chunk_id,
                                            uint32_t near_chunk_radius,
                                            uint32_t scroll_direction,
                                            KumiLayoutTaskRecord *records_out,
                                            size_t records_capacity,
                                            size_t *records_len_out);

KumiImageLayout kumi_layout_images_with_shaper(uint32_t format,
                                               const uint8_t *content_ptr,
                                               size_t content_len,
                                               float viewport_width,
                                               float viewport_height,
                                               KumiHostShaper host_shaper);

KumiRubyLayout kumi_layout_ruby_with_shaper(uint32_t format,
                                            const uint8_t *content_ptr,
                                            size_t content_len,
                                            float viewport_width,
                                            float viewport_height,
                                            KumiHostShaper host_shaper);

KumiVisualLayout kumi_layout_visuals_with_shaper(uint32_t format,
                                                 const uint8_t *content_ptr,
                                                 size_t content_len,
                                                 float viewport_width,
                                                 float viewport_height,
                                                 KumiHostShaper host_shaper);

KumiInlineAtomLayout kumi_layout_inline_atoms_with_shaper(uint32_t format,
                                                          const uint8_t *content_ptr,
                                                          size_t content_len,
                                                          float viewport_width,
                                                          float viewport_height,
                                                          KumiHostShaper host_shaper);

KumiSelectionLayout kumi_layout_selection_fragments_with_shaper(uint32_t format,
                                                                const uint8_t *content_ptr,
                                                                size_t content_len,
                                                                float viewport_width,
                                                                float viewport_height,
                                                                uint32_t selection_start,
                                                                uint32_t selection_end,
                                                                KumiHostShaper host_shaper);

KumiAccessibilityLayout kumi_layout_accessibility_with_shaper(uint32_t format,
                                                              const uint8_t *content_ptr,
                                                              size_t content_len,
                                                              float viewport_width,
                                                              float viewport_height,
                                                              KumiHostShaper host_shaper);

KumiHitRegionLayout kumi_layout_hit_regions_with_shaper(uint32_t format,
                                                        const uint8_t *content_ptr,
                                                        size_t content_len,
                                                        float viewport_width,
                                                        float viewport_height,
                                                        KumiHostShaper host_shaper);

KumiNativeLayout kumi_layout_native_with_shaper(uint32_t format,
                                                const uint8_t *content_ptr,
                                                size_t content_len,
                                                float viewport_width,
                                                float viewport_height,
                                                KumiHostShaper host_shaper);

/* Page numbers and chapter indexes start at 0. */
typedef struct KumiPageRecord {
  uint32_t source_start;
  uint32_t source_end;
} KumiPageRecord;

typedef struct KumiPageLayout {
  KumiPageRecord *records;
  size_t len;
  uint32_t writing_mode;
  uint32_t error_code;
} KumiPageLayout;

typedef struct KumiBookIndex KumiBookIndex;

typedef struct KumiBookPage {
  size_t chapter;
  size_t chapter_page;
  uint32_t source_start;
  uint32_t source_end;
  uint32_t writing_mode;
} KumiBookPage;

/* left and right are screen sides. A number is valid only if its flag is set. */
typedef struct KumiBookSpread {
  size_t left;
  size_t right;
  bool has_left;
  bool has_right;
} KumiBookSpread;

/* Finds the page boundaries of one chapter. The shaper is only called on the
 * calling thread and is not kept after return, so different chapters may be
 * laid out on different threads. Free the result with kumi_page_layout_free. */
KumiPageLayout kumi_layout_pages_with_shaper(uint32_t format,
                                             const uint8_t *content_ptr,
                                             size_t content_len,
                                             float viewport_width,
                                             float viewport_height,
                                             KumiHostShaper host_shaper);

void kumi_page_layout_free(KumiPageLayout layout);

/* A book holds page ranges only. Do not call set_chapter or free while another
 * thread uses the same book. Free it once; null is ignored. */
KumiBookIndex *kumi_book_new(void);

void kumi_book_free(KumiBookIndex *book);

/* Replaces a chapter, or appends one if chapter equals the current count.
 * Copies the records; the caller still frees layout. A failed layout is
 * rejected and any error leaves the book unchanged. */
uint32_t kumi_book_set_chapter(KumiBookIndex *book, size_t chapter, KumiPageLayout layout);

uint32_t kumi_book_page_count(const KumiBookIndex *book, size_t *count);

/* These return KUMI_FFI_ERROR_INVALID_ARGUMENT and leave the output unchanged
 * if no such page exists. A chapter without content has no page. */
uint32_t kumi_book_page(const KumiBookIndex *book, size_t page, KumiBookPage *output);

uint32_t kumi_book_page_at(const KumiBookIndex *book,
                           size_t chapter,
                           uint32_t source_offset,
                           size_t *page);

uint32_t kumi_book_spread(const KumiBookIndex *book,
                          size_t page,
                          bool right_bound,
                          KumiBookSpread *output);

/* An open EPUB 3. Reads may run concurrently on several threads; free it once,
 * after they finish. Null is ignored by free. Files are read on request and never
 * extracted to disk or fetched from the network. */
typedef struct KumiEpub KumiEpub;

/* path is UTF-8. The file stays open until free and must not be modified. */
uint32_t kumi_epub_open_path(const uint8_t *path, size_t path_len, KumiEpub **output);

/* Copies the bytes. */
uint32_t kumi_epub_open_bytes(const uint8_t *data, size_t data_len, KumiEpub **output);

void kumi_epub_free(KumiEpub *epub);

/* The following write a buffer that the caller frees with kumi_ffi_buffer_free.
 * On error the output is unchanged. Paths are UTF-8, relative to the book root,
 * and must match a path returned by kumi_epub_package or kumi_epub_chapter. */

/* JSON: metadata, spine, page_progression, toc and cover. */
uint32_t kumi_epub_package(const KumiEpub *epub, KumiFfiBuffer *output);

/* JSON: xhtml, images indexed by asset id, and anchors (id to source offset).
 * xhtml is self-contained and can be passed to the layout functions. */
uint32_t kumi_epub_chapter(const KumiEpub *epub,
                           const uint8_t *path,
                           size_t path_len,
                           KumiFfiBuffer *output);

/* The bytes of one file, such as an image. */
uint32_t kumi_epub_resource(const KumiEpub *epub,
                            const uint8_t *path,
                            size_t path_len,
                            KumiFfiBuffer *output);

/* Finds the tables in a whole ttf, otf or ttc file. The result points into file. */
uint32_t kumi_font_tables(const uint8_t *file, size_t len, uint32_t index,
                          KumiFontTables *output);

/* Reads palt, or vpal if vertical is true, for each glyph of the font. Pass the
 * glyph ids of horizontal text: vertical forms are looked up here. For glyphs
 * drawn rotated in vertical text, pass false. Missing tables may be null. */
uint32_t kumi_proportional_trims(KumiFontTables tables, bool vertical,
                                 const uint32_t *glyphs, size_t len,
                                 KumiProportionalTrim *output);

void kumi_ffi_buffer_free(KumiFfiBuffer buffer);

void kumi_text_run_layout_free(KumiTextRunLayout layout);

void kumi_chunk_layout_free(KumiChunkLayout layout);

void kumi_chunk_payload_layout_free(KumiChunkPayloadLayout layout);

void kumi_visible_chunk_layout_free(KumiVisibleChunkLayout layout);

void kumi_layout_task_layout_free(KumiLayoutTaskLayout layout);

void kumi_image_layout_free(KumiImageLayout layout);

void kumi_ruby_layout_free(KumiRubyLayout layout);

void kumi_visual_layout_free(KumiVisualLayout layout);

void kumi_inline_atom_layout_free(KumiInlineAtomLayout layout);

void kumi_selection_layout_free(KumiSelectionLayout layout);

void kumi_accessibility_layout_free(KumiAccessibilityLayout layout);

void kumi_hit_region_layout_free(KumiHitRegionLayout layout);

void kumi_native_layout_free(KumiNativeLayout layout);

#ifdef __cplusplus
}
#endif

#endif
