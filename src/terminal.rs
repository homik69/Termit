use std::io::{Read, Write};

const ENTER_SCREEN: &str = "\x1b[?1049h\x1b[?25l";
const LEAVE_SCREEN: &str = "\x1b[?25h\x1b[?1049l";

fn emit(s: &str) {
    print!("{s}");
    let _ = std::io::stdout().flush();
}

pub fn get_termit_size() -> (usize, usize) {
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    if unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut ws) } == 0 && ws.ws_col > 0 {
        (ws.ws_col as usize, ws.ws_row as usize)
    } else {
        (80, 24)
    }
}

pub enum Key {
    Tab,
    CpuScale,
    Up,
    Down,
    Quit,
}

pub struct RawTermit {
    original: libc::termios,
}

impl RawTermit {
    pub fn new() -> std::io::Result<Self> {
        let mut original: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, &mut original) } == -1 {
            return Err(std::io::Error::last_os_error());
        }

        let mut raw = original;
        raw.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ISIG);
        unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw) };

        let default_panic = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            emit(LEAVE_SCREEN);
            default_panic(info);
        }));

        emit(ENTER_SCREEN);
        Ok(RawTermit { original })
    }

    pub fn read_key(&self, timeout_ms: i32) -> Option<Key> {
        let mut poll_fd = libc::pollfd { fd: libc::STDIN_FILENO, events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut poll_fd, 1, timeout_ms) } <= 0 {
            return None;
        }

        let mut buf = [0u8; 4];
        let n = std::io::stdin().read(&mut buf).unwrap_or(0);
        match &buf[..n] {
            [b'q' | b'Q' | 0x03] => Some(Key::Quit),
            [b'\t'] => Some(Key::Tab),
            [b'c' | b'C'] => Some(Key::CpuScale),
            [0x1b, b'[', b'A', ..] => Some(Key::Up),
            [0x1b, b'[', b'B', ..] => Some(Key::Down),
            _ => None,
        }
    }
}

impl Drop for RawTermit {
    fn drop(&mut self) {
        unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &self.original) };
        emit(LEAVE_SCREEN);
    }
}
