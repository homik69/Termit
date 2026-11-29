pub const RESET: &str = "\x1b[0m";
pub const BORDER_COLOR: &str = "\x1b[38;2;120;110;160m";
pub const TITLE_COLOR: &str = "\x1b[38;2;215;180;255m";
pub const LABEL_COLOR: &str = "\x1b[38;2;170;130;240m";
pub const VALUE_COLOR: &str = "\x1b[38;2;240;225;255m";

const GRAPH_COLORS: [&str; 4] = [
    "\x1b[38;2;255;110;180m",
    "\x1b[38;2;220;140;255m",
    "\x1b[38;2;160;140;250m",
    "\x1b[38;2;110;150;240m",
];
const BLOCKS: [char; 9] = [' ', ' ', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

#[derive(Clone, Copy)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl Rect {
    pub fn inner_width(&self) -> usize {
        self.width.saturating_sub(2)
    }

    pub fn inner_height(&self) -> usize {
        self.height.saturating_sub(2)
    }

    pub fn split_horizontal(self, percent: usize) -> (Rect, Rect) {
        let w = self.width * percent / 100;
        (
            Rect { width: w, ..self },
            Rect { x: self.x + w, width: self.width - w, ..self },
        )
    }

    pub fn split_vertical(self, percent: usize) -> (Rect, Rect) {
        let h = self.height * percent / 100;
        (
            Rect { height: h, ..self },
            Rect { y: self.y + h, height: self.height - h, ..self },
        )
    }
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else if max > 3 {
        format!("{}...", truncate(s, max - 3))
    } else {
        truncate(s, max)
    }
}

fn create_window(title: &str, rect: Rect) {
    let title = truncate(title, rect.width.saturating_sub(6));
    let line = "─".repeat(rect.width.saturating_sub(6 + title.chars().count()));
    print!(
        "\x1b[{};{}H{BORDER_COLOR}╭─ {TITLE_COLOR}{title}{RESET} {BORDER_COLOR}{line}─╮{RESET}",
        rect.y, rect.x
    );
}

fn draw_footer(rect: Rect) {
    print!(
        "\x1b[{};{}H{BORDER_COLOR}╰{}╯{RESET}",
        rect.y + rect.height.saturating_sub(1),
        rect.x,
        "─".repeat(rect.inner_width())
    );
}

fn draw_line(rect: Rect, row: usize, content: &str, visible_len: usize) {
    let pad = " ".repeat(rect.inner_width().saturating_sub(visible_len));
    print!(
        "\x1b[{};{}H{BORDER_COLOR}│{RESET}{content}{pad}{BORDER_COLOR}│{RESET}",
        rect.y + 1 + row,
        rect.x
    );
}

fn draw_row(label: &str, value: &str, rect: Rect, row: usize) {
    let value_len = value.chars().count();
    let label = ellipsize(label, rect.width.saturating_sub(5 + value_len));
    let content = format!(" {LABEL_COLOR}{label}{RESET} {VALUE_COLOR}{value}{RESET}");
    draw_line(rect, row, &content, 2 + label.chars().count() + value_len);
}

pub fn draw_panel<L: AsRef<str>, V: AsRef<str>>(
    title: &str,
    rect: Rect,
    rows: impl IntoIterator<Item = (L, V)>,
) {
    create_window(title, rect);
    let mut count = 0;
    for (label, value) in rows.into_iter().take(rect.inner_height()) {
        draw_row(label.as_ref(), value.as_ref(), rect, count);
        count += 1;
    }
    for row in count..rect.inner_height() {
        draw_line(rect, row, "", 0);
    }
    draw_footer(rect);
}

pub fn make_progress_bar(percent: usize, bar_width: usize) -> String {
    let inner = bar_width.saturating_sub(2);
    let filled = percent.min(100) * inner / 100;
    format!("[{}{}]", "█".repeat(filled), "░".repeat(inner - filled))
}

fn bar_char(value: f64, low: f64, high: f64) -> char {
    if value <= low {
        ' '
    } else if value >= high {
        '█'
    } else {
        BLOCKS[(((value - low) / (high - low) * 8.0).round() as usize).clamp(1, 8)]
    }
}

pub fn draw_btop_graph(title: &str, history: &[usize], rect: Rect) {
    create_window(title, rect);

    let inner_h = rect.inner_height();
    let graph_w = rect.width.saturating_sub(10);
    let step = 100.0 / inner_h.max(1) as f64;
    let data: Vec<f64> = std::iter::repeat_n(0, graph_w.saturating_sub(history.len()))
        .chain(history[history.len().saturating_sub(graph_w)..].iter().copied())
        .map(|v| v as f64)
        .collect();

    for r in 0..inner_h {
        let y_low = (inner_h - 1 - r) as f64 * step;
        let y_high = (inner_h - r) as f64 * step;

        let axis = match r {
            0 => "100% ┤".to_string(),
            _ if r == inner_h - 1 => "  0% ┤".to_string(),
            _ if r == inner_h / 2 => format!("{:>3}% ┤", y_high.round() as usize),
            _ => "     │".to_string(),
        };
        let color = GRAPH_COLORS[r * 4 / inner_h];
        let bars: String = data.iter().map(|&v| bar_char(v, y_low, y_high)).collect();

        let content = format!(" {BORDER_COLOR}{axis}{RESET}{color}{bars}{RESET}");
        draw_line(rect, r, &content, 7 + graph_w);
    }

    draw_footer(rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_progress_bar_length() {
        let bar = make_progress_bar(50, 14);
        assert_eq!(bar.chars().count(), 14);
        assert_eq!(bar, "[██████░░░░░░]");
    }

    #[test]
    fn test_draw_btop_graph_no_panic() {
        let rect = Rect { x: 1, y: 1, width: 44, height: 10 };
        draw_btop_graph("Test Graph", &[10, 20, 50, 80, 100], rect);
    }
}
