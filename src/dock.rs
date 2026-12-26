use zhifan::History;

pub struct Dock {
    edge: String,
    ratio: f32,
}

impl Dock {
    pub fn load(db: &History) -> Self {
        Self {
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
        let top = 32f32.min(height * 0.1);
        if self.side() {
            let w = (width * self.ratio).max(360.).min(width);
            [
                if self.edge == "左侧" { 0. } else { width - w },
                top,
                w,
                (height - top - 8.).max(1.),
            ]
        } else {
            let from_top = self.edge == "顶部";
            let h =
                (height * self.ratio)
                    .max(215.)
                    .min(if from_top { height - top } else { height });
            [0., if from_top { top } else { height - h }, width, h]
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
                let [x, y, width, height] = Dock {
                    edge: edge.into(),
                    ratio: 0.29,
                }
                .rect(w, h);
                assert!(x >= 0. && y >= 0. && x + width <= w && y + height <= h);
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
