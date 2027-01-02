# Patches to `gpui`

This is a copy of [gpui 0.3.0](https://crates.io/crates/gpui/0.3.0) (Apache-2.0). The examples, tests,
docs and test fonts are left out, with their entries in `Cargo.toml`. These are the changes.

## Video

- `src/video.rs`: `VideoFrame`, with `VideoTransfer` for HDR, the `VideoSource` trait and `PaintedVideo`. With `VideoSource::blurs_below`, it shows what lies below it
  instead of a picture.
- `src/video/color.rs`: the colors of a video, for all renderers. `VideoFrame::rgb_rows`, `VideoFilter`, `DisplayLight`, and
  `HdrParams` for the curve of ITU-R BT.2390.
- `src/video/picture.rs`, `src/video/params.rs`: where a picture is on systems other than Windows (a `CVPixelBuffer` on
  Apple's, planes in memory elsewhere, and also DMA-BUFs on Linux), and the numbers that the shaders of Metal and wgpu take.
- `src/video/sphere.rs`: videos that go all around a person, for the same systems. A video source asks for one by returning
  a `SphereVideo` as the `keepalive` of its frame, and `SphereParams` are the numbers for its shaders.
- `src/scene.rs`: `PaintSurface` carries a `PaintedVideo`. `Window::paint_surface`, which only Apple's systems have, paints
  one that never changes.
- `src/window.rs`: `Window::paint_video`, and `Window::request_present` to show a new video frame
  without rendering, layout or paint.
- `src/gpui.rs`: exports the new module.
- `src/app.rs`: `App::hide_cursor_until_mouse_moves`, which upstream only calls while typing.
- `src/window.rs`: `Window::pretend_size` lays the window out with another size. A page can then be
  drawn as it's going to be when full screen ends.

## Images

- `src/elements/img.rs`: `ImageSource::has_failed`, for showing something else in its place.
- `src/assets.rs`: a still image loaded with `img()` keeps its compressed file and gives up its
  pixels once they're uploaded, through `RenderImage::from_encoded` and `bytes_to_upload`.
  `src/elements/img.rs`, `src/platform.rs` and `Window::paint_image` use them.
- `src/platform.rs`: an image that would take up more than 256 MiB unpacked isn't decoded, and an animation of
  more than 64 MiB only shows its first frame. Upstream only limits the size of the file.
- `src/window.rs`: `Window::draw_count` and `Window::is_image_painted` tell an image cache which
  images are on screen.

## Scrolling, tooltips and focus

- `src/elements/div.rs`, `src/elements/list.rs`: a notch of the mouse wheel glides instead of
  jumping. It moves 100 pixels for Windows' default of three lines, whatever the line height is.
  `ScrollHandle::glide_by`, `ListState::glide_by` and `ListState::scroll_by_event` do the same from
  code. Touchpads still move the content directly, and so does everything with
  `App::reduce_motion`.
- `src/elements/list.rs`: items that were never drawn count as average ones, so that a scrollbar
  has the right size.
- `src/elements/div.rs`: a click also cancels a tooltip that is still waiting to show. It would
  cover the menu that the click opened.
- `src/window.rs`, `src/elements/div.rs`: `Window::focused_area` says where the element with the focus was
  painted, so that a page can scroll to it.
- `src/elements/div.rs`: `ScrollHandle::target_offset` says where a glide ends.
- `src/window.rs`: a window that Windows still moves or resizes after the app has ended doesn't log an error.

## Frame rate, animations and size

- `src/feel.rs`: `Feel` and `App::set_feel`, for what people can choose: a limit for the frame rate, the
  speed of animations, gliding or jumping, the distance of a notch, and the delay of tooltips.
  `src/elements/animation.rs`, `src/elements/div.rs` and `src/elements/list.rs` follow it.
- `src/frame_pacer.rs`: `FramePacer`, taken out of `src/window.rs`. It keeps the average of a limit that
  doesn't divide the display's rate, like 60 on 144 Hz. What a left-out frame should have shown comes
  with the next one.
- `src/window.rs`: `Window::on_next_refresh`, which the limit doesn't hold back, so that a video keeps its
  own frame rate. `Window::present_count` is for measuring.
- `src/window.rs`, `src/platform.rs`: `Window::on_refresh_after` and `PlatformWindow::schedule_frame_after`,
  for a video that knows when its next picture is due. The frame request callback asks for another frame
  where it relied on Windows asking at every refresh.
- `src/ui_scale.rs`: `Window::set_ui_scale` makes everything in a window larger or smaller.
  `src/window.rs` and `src/platform.rs` convert positions and sizes on their way from and to the platform.

## See-through windows

- `src/window.rs`: `Window::set_backdrop` fills a window with a color that lets what is behind it through. `src/scene.rs` hands
  it to the renderer. `Window::can_show_backdrop` and `PlatformWindow::can_show_backdrop` say whether that works, which it only
  does on Linux so far. Nothing is different without a backdrop.
- `src/color.rs`, `src/style.rs`: `Background::showing_backdrop` and `BoxShadow::showing_backdrop`, for what hides something on a
  page. They put the backdrop in the place of what is below, because a second see-through layer would let it shine through.
  Renderers that don't know them draw the color.

## Selecting text

- `src/text_selection.rs`, `src/text_selection/shown.rs`: people can select text with the mouse, across
  elements. Every text leaves a `TextItem` in the frame during prepaint, and `Window` holds the
  selection: `has_text_selection`, `is_text_selected_at`, `select_all_text`, `copy_selected_text`,
  `clear_text_selection`, `set_text_selection_color`.
- Text is left out if it is in something that can be clicked or dragged, or that has a cursor of its own.
  `InteractiveElement::selectable` overrides that, and `InteractiveElement::text_area` keeps a selection
  inside a panel or a dialog.
- Something that only draws the rows in view calls `insert_text_rows`, `with_text_row` and
  `wants_text_row`, so that copying reaches the other rows too. `List::with_selectable_rows` does that
  for `list()`.
- `src/window.rs` keeps the items of a frame, also those of reused views, and passes on mouse events.
- `src/elements/text.rs` registers the texts and paints the selection behind the glyphs.
- `src/elements/div.rs` decides what is selectable and holds back the click that ends a selection.
- `src/elements/list.rs` and `src/elements/uniform_list.rs` mark rows.
- `src/elements/text.rs`, `src/text_selection/shown.rs`: `StyledText::standing_for` lets parts of a text stand for others,
  like a letter with a picture over it for the name of the picture. People select, copy and find the name.
  `TextLayout::each_box_of` says where such parts are.
- `src/text_selection/shown.rs`: `rows` sorts the glyphs of a row, as `cosmic-text` lists those of a word that is read from
  right to left from its right end.
- `src/element.rs` has `PathHash::as_u64`, and `src/gpui.rs` exports `TextRow`.

## Finding text

- `src/text_marks.rs`: marks behind letters that somebody looks for. `InteractiveElement::text_spot` names a part of a
  view, and `Window::set_text_marks` takes what knows the letters to mark in each one. `Window::marked_text` says where the
  current one is, `each_markable_text` which texts there are, and `first_markable_text` which is the first in view.
- `src/text_selection.rs`: these texts are in the frame's `TextItem`s, so that a view that is drawn from its cache keeps
  them. `Window::is_covered` says whether a dialog or the like lies over an area.
- `src/text_selection/shown.rs`: `each_box_of` finds the boxes of many parts in one pass.
- `src/elements/text.rs`, `src/elements/div.rs`, `src/window.rs`: register the texts and parts, and paint the marks.

## Android

- `src/gpui.rs`: the priority queue for tasks is there on Android too.
- `src/video/picture.rs`: `VideoPicture::HardwareBuffer`, for a picture that is still in the buffer of Android's decoder.
- `src/gestures.rs`, `src/window.rs`: a touch that stops a thrown list is offered as a drag too, so that something above
  the list can take it.
- `src/gestures.rs`, `src/window.rs`, `src/elements/div.rs`, `src/elements/list.rs`: a throw ends once nothing below the
  finger goes any further, so the next tap counts. Elements that scroll say so with `Window::note_scrolled`.
- `src/gestures.rs`, `src/window.rs`: a second finger beside one that an element has claimed as a drag makes a
  `PinchEvent` of the two. The drag is cancelled then. Lists still scroll with one finger and ignore the others.
- `src/window.rs`: `Window::set_back_enabled` passes on whether the app would take the back gesture, which upstream
  only has on `PlatformWindow`.

## Sizes of text

- `src/text_sizes.rs`: `TextSizes` says how large text gets that asks for a size. `Window::set_text_sizes` lets all text of a
  window follow it, with the heights of its lines, in `Window::text_style`. `App::text_sizes` is what the system wants, from
  `Platform::text_sizes`. Upstream only has the factor, and nothing that uses it.
- `src/elements/list.rs`: a list measures its lines anew once the sizes of text have changed.
- `src/elements/list.rs`: `List::with_overhang`, for a first row whose background reaches above the list.

## Text from right to left

- `src/text_system.rs`, `src/text_system/line_layout.rs`, `src/text_system/line.rs`: a paragraph that begins
  with a right-to-left letter is read from right to left. It starts on the right, unless it's told where
  to go. Paragraphs with right-to-left words wrap in reading order.
- `src/text_system.rs` counts from the right place in the third line of a text and the ones after it.
- `src/text_system/line.rs` finds the colours of glyphs that aren't in the text's order.
- `src/elements/text.rs`: `TextLayout::position_for_range` finds the left edge of some letters, whichever way
  they're read.
- `src/elements/text.rs` and `src/text_selection/shown.rs` find positions in them, and
  `is_right_to_left` tells which ones these are.

## Layout from right to left

- `src/direction.rs`, `src/styled.rs`: `Direction`, `App::set_direction` for all windows, `Styled::direction` for an element and what is in
  it, and `Window::direction`. `left` then means the side where lines start. It is a part of `TextStyle`, so it is passed on
  like a colour, and a cached view is drawn again when it changes.
- `src/taffy.rs`: the layout is always made from left to right. `layout_bounds` mirrors the children of an element that
  starts on the right, so nothing else has to know about it, and nothing changes from left to right.
- `src/style.rs`, `src/color.rs`, `src/elements/img.rs`: borders, corners and gradients are mirrored when they're painted.
- `src/elements/div.rs`: `ScrollHandle::offset` counts from the start of the line. The wheel, a notch with Shift and
  `scroll_to_item` follow it.
- `src/elements/list.rs`, `src/elements/uniform_list.rs`: insets and rows that are narrower than the list.
- `src/elements/anchored.rs`: the corners and the offset are mirrored, so a menu opens to the left of the mouse. So does a
  tooltip, in `src/window.rs`.
- `src/elements/svg.rs`: `Svg::follow_direction` for arrows that mean "back" or "next".
- `src/elements/text.rs`, `src/text_system/line.rs`, `src/text_selection/shown.rs`: text starts on the right. The spaces
  that a line was wrapped at don't push it away from the edge, and links, selections and underlines are where the glyphs are.
  `TextLayout::row_at` says where a row of text is.

## Touch and motion

- `src/elements/moved.rs`, `src/scene.rs`: `moved` shifts, scales and fades an element while it's drawn. Its layout stays
  as it is, so a cached view in it is replayed and not rendered. The scene keeps what was painted at its own place, with
  marks where a move begins and ends. `src/window.rs`: hitboxes move along, and `Frame::hit_test` knows where they're seen.
  Without `takes_touches`, all of them pass on what hits them, and screen readers don't find what is in it.
- `src/elements/moved.rs`, `src/window/a11y.rs`: `unread` keeps an element from screen readers while something covers it.
- `src/elements/div.rs`: `aria_live` has a screen reader say an element's label when it appears or changes.
- `src/view.rs`: while a screen reader is on, no view is drawn from its cache, as that adds nothing to the reader's tree.
- `src/scene.rs`: `Change`, with `Window::with_change` and the element `changing`: quads, images and svgs fade, grow or
  swell by themselves right before each present, as animated sprites do. `App::animation_clock` is their time. With a
  `Film`, an image shows one of its parts after another.
- `src/gestures.rs`, `src/window.rs`: `PressEvent` says at once that a finger landed, and when it lets go, scrolls or
  rests. The mouse press of a tap only comes with its release, so `active` never shows on a touchscreen.
- `src/elements/press.rs`, `src/elements/div.rs`: `pressed` lights an element up under the finger, as Android's ripple
  does, and `on_long_press`.
- `src/elements/img.rs`: `fade_in` for images that had to load, and `on_image`, which hands out the image. `src/assets.rs`:
  `RenderImage::average_color`, worked out while the image is decoded.
- `src/window.rs`: `Window::redraw_view` and `Window::request_motion_frame` draw a view again without telling whoever
  observes it.
- `src/window.rs`, `src/gestures.rs`: a tap beside a list that still flies counts. It would only stop the list.
- `src/window.rs`, `src/gestures.rs`: `Window::fling_velocity`.
- `src/view.rs`, `src/window.rs`: `Entity::kept`, for a cached view inside another one. Upstream draws everything in a cached
  view again once anything in it has changed. A view that is only `cached` still behaves that way.
  Where a view is in the frame moves along with the outer one, so a kept view is only reused right after a frame that
  drew or reused it by itself.
  While a screen reader is on, a kept view is always drawn, as nothing from the cache is in its tree.
- `src/window.rs`: `Window::keyboard`. While only the keyboard on the screen moves, just the views that asked for it are
  drawn again, and not the whole window.
- `src/elements/list.rs`: `ListState::place` and `ListState::go_to_place` find an item again after the items were made anew,
  for a list whose rows hold more of them on a wider screen. The place is a share of the item's height.
- `src/work_listener.rs`, `src/app.rs`, `src/executor.rs`: `set_work_listener` tells when the app begins an update or goes on
  with a task of the main thread, and when it's done with it, so that another thread can notice a freeze.
