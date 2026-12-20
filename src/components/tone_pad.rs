//! The tone pad: a two-axis pad that shapes every keystroke.
//!
//! Dragging the dot sends `AudioCommand::SetTonePad` to the engine on every
//! pointer move, so the change is heard on the next keypress right away. The
//! config is written only when the drag ends (pointer up or leaving the pad):
//! `config_writer::apply` rewrites the whole config file on every real change,
//! and doing that per pointer move would rewrite it dozens of times a second.
//!
//! The preview after a drag plays one keydown through the engine with the new
//! tone, so the pad can be tuned without leaving Settings.

use crate::libs::audio::{ AudioCommand, AudioContext };
use crate::utils::config::use_config;
use dioxus::html::point_interaction::InteractionElementOffset;
use dioxus::prelude::*;
use std::rc::Rc;
use std::sync::Arc;

/// The pad's on-screen size in CSS pixels. `axes_from_pointer` divides by these
/// and the pad container below sizes itself from the same constants.
const PAD_WIDTH: f64 = 240.0;
const PAD_HEIGHT: f64 = 170.0;

/// Turns a pointer position inside the pad into the tone pad's axes.
///
/// `x`: -1.0 (left edge, thocky) ..= 1.0 (right edge, clacky).
/// `y`: -1.0 (top edge, light) ..= 1.0 (bottom edge, heavy).
fn axes_from_pointer(x_px: f64, y_px: f64) -> (f32, f32) {
    let x = ((x_px / PAD_WIDTH) * 2.0 - 1.0).clamp(-1.0, 1.0) as f32;
    let y = ((y_px / PAD_HEIGHT) * 2.0 - 1.0).clamp(-1.0, 1.0) as f32;
    (x, y)
}

#[component]
pub fn TonePad() -> Element {
    let strings = crate::i18n::use_strings();
    let (config, update_config) = use_config();
    let audio_ctx = use_context::<Arc<AudioContext>>();

    let mut x = use_signal(|| config().tone_pad_x);
    let mut y = use_signal(|| config().tone_pad_y);
    let mut dragging = use_signal(|| false);

    // Follow the saved config when it changes without a pointer event (the
    // reset button here, "Reset to Defaults", a write from elsewhere).
    use_effect(move || {
        let c = config();
        x.set(c.tone_pad_x);
        y.set(c.tone_pad_y);
    });

    // Move the dot, tell the engine, and optionally persist.
    let apply: Rc<dyn Fn(PointerEvent, bool)> = {
        let update_config = update_config.clone();
        let audio_ctx = audio_ctx.clone();
        Rc::new(move |evt: PointerEvent, persist: bool| {
            // `Signal::set` needs `&mut self`; the closure is `Fn`, so take a
            // fresh handle (Signal is Copy) inside the body.
            let mut x = x;
            let mut y = y;
            let p = evt.element_coordinates();
            let (nx, ny) = axes_from_pointer(p.x, p.y);
            x.set(nx);
            y.set(ny);
            audio_ctx.send(AudioCommand::SetTonePad { x: nx, y: ny });
            if persist {
                update_config(
                    Box::new(move |config| {
                        config.tone_pad_x = nx;
                        config.tone_pad_y = ny;
                    })
                );
            }
        })
    };

    // Persist whatever the dot currently holds. Used when the pointer leaves
    // the pad mid-drag, where there are no coordinates to apply.
    let persist_current: Rc<dyn Fn()> = {
        let update_config = update_config.clone();
        let x = x;
        let y = y;
        Rc::new(move || {
            let nx = x();
            let ny = y();
            update_config(
                Box::new(move |config| {
                    config.tone_pad_x = nx;
                    config.tone_pad_y = ny;
                })
            );
        })
    };

    let left_pct = ((x() + 1.0) / 2.0 * 100.0).clamp(0.0, 100.0);
    let top_pct = ((y() + 1.0) / 2.0 * 100.0).clamp(0.0, 100.0);

    rsx! {
      div { class: "space-y-2",
        div { class: "text-sm font-medium text-base-content",
          "{strings.settings.tone_pad_title}"
        }
        div { class: "text-xs text-base-content/70",
          "{strings.settings.tone_pad_description}"
        }
        div { class: "flex items-stretch gap-3 pt-2",
          // Vertical axis legend, top (light) to bottom (heavy).
          div {
            class: "flex flex-col justify-between items-end text-xs text-base-content/60 shrink-0",
            style: "height: {PAD_HEIGHT}px; width: 4.25rem;",
            span { "{strings.settings.tone_pad_light}" }
            span { "{strings.settings.tone_pad_heavy}" }
          }
          div { class: "flex flex-col gap-1",
            div {
              class: "relative rounded-box border border-base-300 bg-base-200 cursor-crosshair select-none overflow-hidden",
              style: "width: {PAD_WIDTH}px; height: {PAD_HEIGHT}px; touch-action: none; background-image: radial-gradient(circle, rgba(128, 128, 128, 0.35) 1.5px, transparent 1.5px); background-size: 20px 20px;",
              onpointerdown: {
                  let apply = apply.clone();
                  move |evt: PointerEvent| {
                      dragging.set(true);
                      apply(evt, false);
                  }
              },
              onpointermove: {
                  let apply = apply.clone();
                  move |evt: PointerEvent| {
                      if dragging() {
                          apply(evt, false);
                      }
                  }
              },
              onpointerup: {
                  let apply = apply.clone();
                  let persist_current = persist_current.clone();
                  let audio_ctx = audio_ctx.clone();
                  move |evt: PointerEvent| {
                      if dragging() {
                          dragging.set(false);
                          apply(evt, false);
                          persist_current();
                          audio_ctx.preview_key();
                      }
                  }
              },
              onpointerleave: {
                  let persist_current = persist_current.clone();
                  let audio_ctx = audio_ctx.clone();
                  move |_| {
                      if dragging() {
                          dragging.set(false);
                          persist_current();
                          audio_ctx.preview_key();
                      }
                  }
              },
              // Centre lines of the two axes.
              div {
                class: "absolute pointer-events-none",
                style: "left: 50%; top: 0; bottom: 0; width: 1px; background: rgba(128, 128, 128, 0.25);",
              }
              div {
                class: "absolute pointer-events-none",
                style: "top: 50%; left: 0; right: 0; height: 1px; background: rgba(128, 128, 128, 0.25);",
              }
              // The draggable dot.
              div {
                class: "absolute rounded-full border-2 border-primary bg-base-100 shadow",
                style: "width: 22px; height: 22px; left: {left_pct}%; top: {top_pct}%; transform: translate(-50%, -50%); pointer-events: none;",
              }
            }
            // Horizontal axis legend, left (thocky) to right (clacky).
            div {
              class: "flex justify-between text-xs text-base-content/60",
              style: "width: {PAD_WIDTH}px;",
              span { "{strings.settings.tone_pad_thocky}" }
              span { "{strings.settings.tone_pad_clacky}" }
            }
          }
        }
        div { class: "pt-1",
          button {
            class: "btn btn-soft btn-xs",
            onclick: {
                let audio_ctx = audio_ctx.clone();
                move |_| {
                    x.set(0.0);
                    y.set(0.0);
                    audio_ctx.send(AudioCommand::SetTonePad { x: 0.0, y: 0.0 });
                    update_config(
                        Box::new(|config| {
                            config.tone_pad_x = 0.0;
                            config.tone_pad_y = 0.0;
                        })
                    );
                }
            },
            "{strings.settings.tone_pad_reset}"
          }
        }
      }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_centre_of_the_pad_is_neutral() {
        assert_eq!(axes_from_pointer(PAD_WIDTH / 2.0, PAD_HEIGHT / 2.0), (0.0, 0.0));
    }

    #[test]
    fn the_edges_map_to_the_ends_of_each_axis() {
        assert_eq!(axes_from_pointer(0.0, 0.0), (-1.0, -1.0));
        assert_eq!(axes_from_pointer(PAD_WIDTH, PAD_HEIGHT), (1.0, 1.0));
    }

    #[test]
    fn a_pointer_outside_the_pad_is_clamped_to_the_edge() {
        assert_eq!(axes_from_pointer(-50.0, -50.0), (-1.0, -1.0));
        assert_eq!(axes_from_pointer(PAD_WIDTH + 50.0, PAD_HEIGHT + 50.0), (1.0, 1.0));
    }

    #[test]
    fn left_is_thocky_and_the_bottom_is_heavy() {
        let (x, y) = axes_from_pointer(10.0, PAD_HEIGHT - 10.0);
        assert!(x < -0.8, "x {x} should be near thocky");
        assert!(y > 0.8, "y {y} should be near heavy");
    }
}
