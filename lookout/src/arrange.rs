/// A frame in screen points, with y going up as in AppKit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub struct Layout {
    pub project: Frame,
    pub files: Vec<Frame>,
    pub terminals: Vec<Frame>,
}

pub const GAP: f64 = 8.0;

/// The project window keeps its width at the left edge, full height; file windows take the
/// top half on the right and terminal windows the bottom half, or all of it when alone.
pub fn layout(screen: Frame, project_width: f64, files: usize, terminals: usize) -> Layout {
    let project = Frame {
        x: screen.x,
        y: screen.y,
        w: project_width,
        h: screen.h,
    };
    let x = screen.x + project_width + GAP;
    let w = screen.x + screen.w - x;
    let split = files > 0 && terminals > 0;
    let h = if split {
        (screen.h - GAP) / 2.0
    } else {
        screen.h
    };
    let row = |n: usize, y: f64| -> Vec<Frame> {
        let each = (w - GAP * (n as f64 - 1.0)) / n as f64;
        (0..n)
            .map(|i| Frame {
                x: x + i as f64 * (each + GAP),
                y,
                w: each,
                h,
            })
            .collect()
    };
    let top = screen.y + screen.h - h;
    Layout {
        project,
        files: if files > 0 {
            row(files, top)
        } else {
            Vec::new()
        },
        terminals: if terminals > 0 {
            row(terminals, screen.y)
        } else {
            Vec::new()
        },
    }
}

/// The accessibility text for what a click will make, such as "project, 1 file, 2 terminals".
pub fn describe(files: usize, terminals: usize) -> String {
    let mut parts = vec!["project".to_string()];
    let count = |n: usize, one: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {one}s")),
    };
    parts.extend(count(files, "file"));
    parts.extend(count(terminals, "terminal"));
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Frame = Frame {
        x: 0.0,
        y: 25.0,
        w: 1508.0,
        h: 800.0,
    };

    fn frame(x: f64, y: f64, w: f64, h: f64) -> Frame {
        Frame { x, y, w, h }
    }

    #[test]
    fn project_alone_goes_to_the_left_edge_at_full_height() {
        let l = layout(SCREEN, 500.0, 0, 0);
        assert_eq!(l.project, frame(0.0, 25.0, 500.0, 800.0));
        assert!(l.files.is_empty() && l.terminals.is_empty());
    }

    #[test]
    fn only_terminals_fill_the_right_side() {
        let l = layout(SCREEN, 500.0, 0, 2);
        assert_eq!(
            l.terminals,
            [
                frame(508.0, 25.0, 496.0, 800.0),
                frame(1012.0, 25.0, 496.0, 800.0)
            ]
        );
    }

    #[test]
    fn only_files_fill_the_right_side() {
        let l = layout(SCREEN, 500.0, 1, 0);
        assert_eq!(l.files, [frame(508.0, 25.0, 1000.0, 800.0)]);
    }

    #[test]
    fn files_take_the_top_half_and_terminals_the_bottom() {
        let l = layout(SCREEN, 500.0, 2, 1);
        assert_eq!(
            l.files,
            [
                frame(508.0, 429.0, 496.0, 396.0),
                frame(1012.0, 429.0, 496.0, 396.0)
            ]
        );
        assert_eq!(l.terminals, [frame(508.0, 25.0, 1000.0, 396.0)]);
    }

    #[test]
    fn describes_the_layout() {
        assert_eq!(describe(0, 0), "project");
        assert_eq!(describe(1, 2), "project, 1 file, 2 terminals");
        assert_eq!(describe(3, 1), "project, 3 files, 1 terminal");
    }
}
