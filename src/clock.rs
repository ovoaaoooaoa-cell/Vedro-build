use super::*;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Threading::*;

const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 60);

// One-shot deadlines keep the time spent drawing out of the next frame interval.
pub struct FrameClock {
    timer: HANDLE,
    next: Instant,
}
impl FrameClock {
    pub fn new() -> Self {
        let timer = unsafe {
            CreateWaitableTimerExW(
                nil(),
                nil(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS,
            )
        };
        Self {
            timer,
            next: Instant::now(),
        }
    }
    pub fn wait(&mut self, process_input: bool) -> bool {
        let now = Instant::now();
        if self.next <= now {
            self.next += PERIOD;
            if self.next <= now {
                self.next = now + PERIOD;
            }
            return true;
        }
        let remaining = self.next.saturating_duration_since(now);
        let due = -((remaining.as_nanos() / 100).max(1) as i64);
        unsafe {
            let armed =
                !self.timer.is_null() && SetWaitableTimer(self.timer, &due, 0, None, nil(), 0) != 0;
            let timeout = if armed {
                INFINITE
            } else {
                remaining.as_millis() as u32 + 1
            };
            if process_input {
                let count = u32::from(armed);
                let result = MsgWaitForMultipleObjectsEx(
                    count,
                    &self.timer,
                    timeout,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
                if result == WAIT_OBJECT_0 + count {
                    return false;
                }
            } else if armed {
                WaitForSingleObject(self.timer, INFINITE);
            } else {
                std::thread::sleep(remaining);
            }
        }
        self.next += PERIOD;
        true
    }
}
impl Drop for FrameClock {
    fn drop(&mut self) {
        if !self.timer.is_null() {
            unsafe {
                CloseHandle(self.timer);
            }
        }
    }
}
