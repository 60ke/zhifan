//! View transformations use logical window coordinates. A 1:1 preview maps a
//! source pixel to a device pixel, also on displays with fractional scaling.
use super::Panel;
use gpui::*;
use std::{cell::Cell, rc::Rc, sync::Arc};

#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum Zoom {
    #[default]
    Fit,
    Width,
    Height,
    Actual,
    In,
    Out,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum FitMode {
    #[default]
    Window,
    Width,
    Height,
}

#[derive(Clone, Copy, Default)]
struct Camera {
    zoom: Option<f32>, // device pixels per image pixel
    fit: FitMode,
    center: Option<[f32; 2]>,
}

#[derive(Clone, Copy)]
struct Layout {
    scale: f32,
    origin: [f32; 2],
}

#[derive(Clone, Copy, Default)]
struct Viewport {
    bounds: Bounds<Pixels>,
    dpi: f32,
    image: [f32; 2],
}

impl Viewport {
    fn size(self) -> [f32; 2] {
        [
            self.bounds.size.width.into(),
            self.bounds.size.height.into(),
        ]
    }

    fn layout(self, camera: Camera) -> Layout {
        let [w, h] = self.size();
        let [iw, ih] = self.image;
        let fit = (w / iw).min(h / ih).min(1. / self.dpi);
        let scale = match camera.zoom {
            Some(z) => z / self.dpi,
            None if camera.fit == FitMode::Height => (h / ih).min(8. / self.dpi),
            None if camera.fit == FitMode::Width => (w / iw).min(8. / self.dpi),
            None => fit,
        }
        .max(fit);
        let center = camera.center.unwrap_or([
            if camera.fit == FitMode::Height {
                0.
            } else {
                iw / 2.
            },
            if camera.fit == FitMode::Width {
                0.
            } else {
                ih / 2.
            },
        ]);
        let start = |span: f32, length: f32, at: f32| {
            let slack = span - length * scale;
            if slack >= 0. {
                slack / 2.
            } else {
                (span / 2. - at * scale).clamp(slack, 0.)
            }
        };
        Layout {
            scale,
            origin: [start(w, iw, center[0]), start(h, ih, center[1])],
        }
    }

    fn change(self, camera: &mut Camera, zoom: Zoom, cursor: Option<[f32; 2]>) {
        if matches!(zoom, Zoom::Fit | Zoom::Width | Zoom::Height) {
            *camera = Camera {
                fit: match zoom {
                    Zoom::Width => FitMode::Width,
                    Zoom::Height => FitMode::Height,
                    _ => FitMode::Window,
                },
                ..Default::default()
            };
            return;
        }
        let factor = match zoom {
            Zoom::Actual => 1.,
            Zoom::In => self.layout(*camera).scale * self.dpi * 1.25,
            Zoom::Out => self.layout(*camera).scale * self.dpi / 1.25,
            _ => unreachable!(),
        };
        self.zoom(camera, factor, cursor);
    }

    fn zoom(self, camera: &mut Camera, factor: f32, cursor: Option<[f32; 2]>) {
        let old = self.layout(*camera);
        let [w, h] = self.size();
        let mid = [w / 2., h / 2.];
        let cursor = cursor.unwrap_or(mid);
        *camera = Camera {
            zoom: Some(factor.min(8.)),
            ..Default::default()
        };
        let next = self.layout(*camera).scale;
        if next <= self.layout(Camera::default()).scale {
            *camera = Camera::default();
            return;
        }
        camera.center = Some(std::array::from_fn(|i| {
            (cursor[i] - old.origin[i]) / old.scale + (mid[i] - cursor[i]) / next
        }));
    }

    fn pan(self, camera: &mut Camera, delta: [f32; 2]) {
        let layout = self.layout(*camera);
        let size = self.size();
        camera.center = Some(std::array::from_fn(|i| {
            (size[i] / 2. - layout.origin[i] - delta[i]) / layout.scale
        }));
        // Store the clamped center so reversing direction at an edge is immediate.
        let adjusted = self.layout(*camera);
        camera.center = Some(std::array::from_fn(|i| {
            (size[i] / 2. - adjusted.origin[i]) / adjusted.scale
        }));
    }

    fn local(self, p: Point<Pixels>) -> [f32; 2] {
        [
            (p.x - self.bounds.origin.x).into(),
            (p.y - self.bounds.origin.y).into(),
        ]
    }
}

#[derive(Default)]
pub(super) struct Viewer {
    camera: Camera,
    gesture: super::ScrollGesture,
    drag: Option<Point<Pixels>>,
    viewport: Rc<Cell<Option<Viewport>>>,
}

impl Viewer {
    pub fn mode(&self) -> String {
        match self.camera.zoom {
            Some(value) => format!("{:.1}%", value * 100.),
            None if self.camera.fit == FitMode::Height => "适应高度".into(),
            None if self.camera.fit == FitMode::Width => "适应宽度".into(),
            None => "适应窗口".into(),
        }
    }

    pub fn change(&mut self, zoom: Zoom) {
        self.gesture = Default::default();
        if let Some(view) = self.viewport.get() {
            view.change(&mut self.camera, zoom, None);
        } else {
            // Accept preset keys even while a large PNG is decoding.
            self.camera = match zoom {
                Zoom::Height => Camera {
                    fit: FitMode::Height,
                    ..Default::default()
                },
                Zoom::Width => Camera {
                    fit: FitMode::Width,
                    ..Default::default()
                },
                Zoom::Fit => Camera::default(),
                Zoom::Actual => Camera {
                    zoom: Some(1.),
                    ..Default::default()
                },
                _ => self.camera,
            };
        }
    }

    pub fn key(&mut self, key: &str) -> bool {
        let preset = match key {
            "0" => Zoom::Fit,
            "1" => Zoom::Actual,
            "w" => Zoom::Width,
            "h" => Zoom::Height,
            "+" | "=" => Zoom::In,
            "-" => Zoom::Out,
            _ => {
                let Some(view) = self.viewport.get() else {
                    return false;
                };
                let axis = usize::from(self.camera.fit != FitMode::Height);
                let along = |distance| {
                    if axis == 0 {
                        [distance, 0.]
                    } else {
                        [0., distance]
                    }
                };
                let delta = match key {
                    "left" => [48., 0.],
                    "right" => [-48., 0.],
                    "up" => [0., 48.],
                    "down" => [0., -48.],
                    "pageup" => along(view.size()[axis] * 0.9),
                    "pagedown" => along(-view.size()[axis] * 0.9),
                    "home" => along(view.image[axis] * view.layout(self.camera).scale),
                    "end" => along(-view.image[axis] * view.layout(self.camera).scale),
                    _ => return false,
                };
                view.pan(&mut self.camera, delta);
                return true;
            }
        };
        self.change(preset);
        true
    }

    pub fn render(&self, photo: Arc<super::pictures::Photo>, cx: &Context<Panel>) -> Div {
        let camera = self.camera;
        let viewport = self.viewport.clone();
        div()
            .size_full()
            .overflow_hidden()
            .cursor(if self.drag.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_scroll_wheel(cx.listener(|p, e: &ScrollWheelEvent, _, cx| {
                let v = &mut p.images.viewer;
                let Some(view) = v.viewport.get() else { return };
                let delta = e.delta.pixel_delta(px(48.));
                let [dx, dy] = [f32::from(delta.x), f32::from(delta.y)];
                if e.modifiers.control || e.modifiers.platform {
                    let scale = view.layout(v.camera).scale * view.dpi;
                    view.zoom(
                        &mut v.camera,
                        scale * 1.25_f32.powf((dy / 48.).clamp(-4., 4.)),
                        Some(view.local(e.position)),
                    );
                } else {
                    let movement = if v.camera.fit != FitMode::Window {
                        let distance = v.gesture.delta(
                            dx.into(),
                            dy.into(),
                            e.delta.precise(),
                            e.touch_phase,
                            std::time::Instant::now(),
                        ) as f32;
                        if v.camera.fit == FitMode::Height {
                            [distance, 0.]
                        } else {
                            [0., distance]
                        }
                    } else if e.modifiers.shift && dx == 0. {
                        [dy, 0.]
                    } else {
                        [dx, dy]
                    };
                    view.pan(&mut v.camera, movement);
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|p, e: &MouseDownEvent, _, cx| {
                    let v = &mut p.images.viewer;
                    let Some(view) = v.viewport.get() else { return };
                    if e.click_count == 2 {
                        let zoom = if view.layout(v.camera).scale * view.dpi >= 0.999 {
                            Zoom::Fit
                        } else {
                            Zoom::Actual
                        };
                        view.change(&mut v.camera, zoom, Some(view.local(e.position)));
                        v.drag = None;
                    } else {
                        v.drag = Some(e.position);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|p, e: &MouseMoveEvent, _, cx| {
                let v = &mut p.images.viewer;
                if let Some(prev) = v.drag
                    && let Some(view) = v.viewport.get()
                {
                    v.drag = e.dragging().then_some(e.position);
                    if e.dragging() {
                        view.pan(
                            &mut v.camera,
                            [
                                (e.position.x - prev.x).into(),
                                (e.position.y - prev.y).into(),
                            ],
                        );
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|p, _, _, cx| {
                    p.images.viewer.drag = None;
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|p, _, _, cx| {
                    if p.images.viewer.drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
                            return;
                        }
                        let dpi = window.scale_factor();
                        let view = Viewport {
                            bounds,
                            dpi,
                            image: [photo.width as f32, photo.height as f32],
                        };
                        viewport.set(Some(view));
                        let layout = view.layout(camera);
                        let edge = |axis: usize, source: u32| {
                            let base = if axis == 0 {
                                bounds.origin.x
                            } else {
                                bounds.origin.y
                            };
                            px(((f32::from(base)
                                + layout.origin[axis]
                                + source as f32 * layout.scale)
                                * dpi)
                                .round()
                                / dpi)
                        };
                        for (x, y, tile) in &photo.tiles {
                            let pixels = tile.size(0);
                            let left = edge(0, *x);
                            let top = edge(1, *y);
                            let width = (edge(0, *x + u32::from(pixels.width)) - left).max(
                                if photo.width == u32::from(pixels.width) {
                                    px(1. / dpi)
                                } else {
                                    px(0.)
                                },
                            );
                            let height = (edge(1, *y + u32::from(pixels.height)) - top).max(
                                if photo.height == u32::from(pixels.height) {
                                    px(1. / dpi)
                                } else {
                                    px(0.)
                                },
                            );
                            let rect = Bounds::new(point(left, top), size(width, height));
                            if width > px(0.) && height > px(0.) && rect.intersects(&bounds) {
                                let _ = window.paint_image(
                                    rect,
                                    Corners::default(),
                                    tile.clone(),
                                    0,
                                    false,
                                );
                            }
                        }
                    },
                )
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Camera, Viewport, Zoom};
    use gpui::{Bounds, point, px, size};

    fn viewport() -> Viewport {
        Viewport {
            bounds: Bounds::new(point(px(0.), px(0.)), size(px(400.), px(300.))),
            dpi: 2.,
            image: [800., 4800.],
        }
    }

    #[test]
    fn fit_width_and_reverse_at_bottom() {
        let view = viewport();
        let mut camera = Camera::default();
        assert_eq!(view.layout(camera).origin, [175., 0.]);
        view.change(&mut camera, Zoom::Width, None);
        assert_eq!(view.layout(camera).origin, [0., 0.]);
        view.pan(&mut camera, [500., -5000.]);
        assert_eq!(view.layout(camera).origin, [0., -2100.]);
        view.pan(&mut camera, [0., 12.]);
        assert_eq!(view.layout(camera).origin, [0., -2088.]);
    }

    #[test]
    fn wide_image_can_start_before_decode_and_page_to_both_edges() {
        let mut viewer = super::Viewer::default();
        assert!(viewer.key("h"));
        let view = Viewport {
            image: [4800., 600.],
            ..viewport()
        };
        viewer.viewport.set(Some(view));
        assert_eq!(view.layout(viewer.camera).origin, [0., 0.]);
        assert!(viewer.key("pagedown"));
        assert_eq!(view.layout(viewer.camera).origin, [-360., 0.]);
        assert!(viewer.key("end"));
        assert_eq!(view.layout(viewer.camera).origin, [-2000., 0.]);
        assert!(viewer.key("pageup"));
        assert_eq!(view.layout(viewer.camera).origin, [-1640., 0.]);
        assert!(viewer.key("home"));
        assert_eq!(view.layout(viewer.camera).origin, [0., 0.]);
        assert!(viewer.key("0"));
        assert_eq!(viewer.mode(), "适应窗口");
    }

    #[test]
    fn device_pixels_and_cursor_anchor() {
        let view = Viewport {
            dpi: 1.25,
            ..viewport()
        };
        let mut camera = Camera::default();
        view.change(&mut camera, Zoom::Actual, None);
        let old = view.layout(camera);
        assert_eq!(old.scale * view.dpi, 1.);
        let cursor = [140., 95.];
        view.change(&mut camera, Zoom::In, Some(cursor));
        let new = view.layout(camera);
        for (i, c) in cursor.into_iter().enumerate() {
            assert!(
                ((c - old.origin[i]) / old.scale - (c - new.origin[i]) / new.scale).abs() < 0.001
            );
        }
        view.zoom(&mut camera, 100., None);
        assert_eq!(view.layout(camera).scale * view.dpi, 8.);
        view.zoom(&mut camera, 0., None);
        assert_eq!(view.layout(camera).origin, [175., 0.]);
    }
}
