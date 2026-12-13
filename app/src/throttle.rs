// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG; added throttle_with_burst.

use std::time::Duration;
use std::{pin, task};

use futures_lite::{Stream, ready};
use instant::Instant;
use pin::Pin;
use task::{Context, Poll};
use warpui::r#async::Timer;

pub struct Throttle<S> {
    period: Duration,
    stream: S,
    timer: Option<Timer>,
}

pub fn throttle<S: Stream>(period: Duration, stream: S) -> impl Stream<Item = S::Item> {
    Throttle {
        period,
        stream,
        timer: None,
    }
}

impl<S: Stream> Stream for Throttle<S> {
    type Item = S::Item;

    fn poll_next(mut self: Pin<&mut Self>, ctx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if let Some(timer) = self.as_mut().timer() {
            ready!(timer.poll_next(ctx));

            let mut stream = self.as_mut().stream();
            let mut last_poll = Poll::Pending;
            while let Poll::Ready(item) = stream.as_mut().poll_next(ctx) {
                if item.is_none() {
                    // Stream has been closed.
                    self.set_timer(None);
                    return Poll::Ready(None);
                }
                last_poll = Poll::Ready(item)
            }

            if last_poll.is_ready() {
                let timer = Timer::after(self.period);
                self.set_timer(Some(timer));
            } else {
                self.set_timer(None);
            }
            last_poll
        } else {
            let item = ready!(self.as_mut().stream().poll_next(ctx));
            let timer = Timer::after(self.period);
            self.set_timer(Some(timer));
            Poll::Ready(item)
        }
    }
}

impl<S> Throttle<S> {
    fn timer(self: Pin<&mut Self>) -> Option<Pin<&mut Timer>> {
        if self.timer.is_some() {
            Some(unsafe { self.map_unchecked_mut(|s| s.timer.as_mut().unwrap()) })
        } else {
            None
        }
    }

    fn stream(self: Pin<&mut Self>) -> Pin<&mut S> {
        unsafe { self.map_unchecked_mut(|s| &mut s.stream) }
    }

    fn set_timer(self: Pin<&mut Self>, timer: Option<Timer>) {
        unsafe {
            self.get_unchecked_mut().timer = timer;
        }
    }
}

/// Passes on at most one item a `period` in the long run, as [`throttle`] does, but lets up to
/// `burst` items through at once when fewer have passed lately. A key's echo that arrives in
/// several pieces is shown piece by piece without waiting, while steady output stays at the same
/// rate. Items that arrive while it waits are merged into the last one.
pub fn throttle_with_burst<S: Stream>(
    period: Duration,
    burst: u32,
    stream: S,
) -> impl Stream<Item = S::Item> {
    BurstThrottle {
        stream,
        limit: BurstLimit::new(period, burst),
        timer: None,
    }
}

/// When the next item may pass. `full_at` is the time at which the whole burst is available again:
/// each item moves it one period further, and an item may pass while it is less than `burst`
/// periods ahead.
struct BurstLimit {
    period: Duration,
    burst: u32,
    full_at: Option<Instant>,
}

impl BurstLimit {
    fn new(period: Duration, burst: u32) -> Self {
        Self {
            period,
            burst: burst.max(1),
            full_at: None,
        }
    }

    /// How long an item has to wait at `now`; zero if it may pass.
    fn wait(&self, now: Instant) -> Duration {
        let ahead = self
            .full_at
            .map_or(Duration::ZERO, |at| at.saturating_duration_since(now));
        ahead.saturating_sub(self.period * (self.burst - 1))
    }

    fn pass(&mut self, now: Instant) {
        self.full_at = Some(self.full_at.map_or(now, |at| at.max(now)) + self.period);
    }
}

struct BurstThrottle<S> {
    stream: S,
    limit: BurstLimit,
    timer: Option<Timer>,
}

impl<S: Stream> Stream for BurstThrottle<S> {
    type Item = S::Item;

    fn poll_next(self: Pin<&mut Self>, ctx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        // SAFETY: `stream` is never moved out of the pinned struct; the other fields are not
        // treated as pinned (`Timer` is `Unpin`).
        let this = unsafe { self.get_unchecked_mut() };
        loop {
            if let Some(timer) = this.timer.as_mut() {
                ready!(Pin::new(timer).poll_next(ctx));
                this.timer = None;
            }
            let wait = this.limit.wait(Instant::now());
            if wait.is_zero() {
                break;
            }
            this.timer = Some(Timer::after(wait));
        }

        // SAFETY: as above.
        let mut stream = unsafe { Pin::new_unchecked(&mut this.stream) };
        let Some(mut last) = ready!(stream.as_mut().poll_next(ctx)) else {
            return Poll::Ready(None);
        };
        // Whatever else has arrived is covered by the same item.
        while let Poll::Ready(Some(item)) = stream.as_mut().poll_next(ctx) {
            last = item;
        }
        this.limit.pass(Instant::now());
        Poll::Ready(Some(last))
    }
}

#[cfg(test)]
#[path = "throttle_tests.rs"]
mod tests;
