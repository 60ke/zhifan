use zhifan::History;

#[derive(PartialEq, Clone, Debug)]
pub struct Dock {
    length: f32,
    edge: String,
    ratio: f32,
}

impl Dock {
    pub fn load(db: &History) -> Self {
        Self {
            length: match db.setting("length").as_deref() {
                Some("0.6") => 0.6,
                Some("0.8") => 0.8,
                _ => 1.,
            },
            edge: db.setting("edge").unwrap_or_default(),
            ratio: match db.setting("ratio").as_deref() {
                Some("0.22") => 0.22,
                Some("0.35") => 0.35,
                _ => 0.29,
            },
        }
    }

    pub fn side(&self) -> bool {
        matches!(self.edge.as_str(), "左侧" | "右侧")
    }

    // Coordinates relative to the active display in logical pixels.
    pub fn rect(&self, width: f32, height: f32) -> [f32; 4] {
        self.layout(width, height, 32f32.min(height * 0.1))
    }

    pub fn layout(&self, width: f32, height: f32, top: f32) -> [f32; 4] {
        let available = (height - top - 8.).max(1.);
        if self.side() {
            let h = (available * self.length).max(300.).min(available);
            let w = (width * self.ratio).max(360.).min(width);
            [
                if self.edge == "左侧" { 0. } else { width - w },
                top + (available - h) / 2.,
                w,
                h,
            ]
        } else {
            let from_top = self.edge == "顶部";
            let h =
                (height * self.ratio)
                    .max(215.)
                    .min(if from_top { height - top } else { height });
            let w = (width * self.length).max(600.).min(width);
            [
                (width - w) / 2.,
                if from_top { top } else { height - h },
                w,
                h,
            ]
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dock_positions_stay_inside_display() {
        for (w, h) in [(1920., 1080.), (1280., 720.), (320., 220.)] {
            for edge in ["左侧", "右侧", "顶部", "底部"] {
                for length in [0.6, 0.8, 1.] {
                    let [x, y, width, height] = Dock {
                        edge: edge.into(),
                        ratio: 0.29,
                        length,
                    }
                    .rect(w, h);
                    assert!(x >= 0. && y >= 0. && x + width <= w && y + height <= h);
                    if matches!(edge, "底部" | "顶部") {
                        assert!((2. * x + width - w).abs() < 0.01);
                    } else {
                        assert!((2. * y + height - h - 32f32.min(h * 0.1) + 8.).abs() < 0.01);
                    }
                    if edge == "右侧" {
                        assert_eq!(x + width, w)
                    }
                    if edge == "底部" {
                        assert_eq!(y + height, h)
                    }
                }
            }
        }
    }
}
