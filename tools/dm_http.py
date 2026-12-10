"""Pace automated requests and share server cooldowns across URLs on a host."""

import time
from datetime import UTC
from email.message import Message
from email.utils import parsedate_to_datetime
from urllib.parse import urlsplit

_REQUEST_INTERVAL = 1.1
_COOLDOWN_BUDGET = 120.0


def _retry_after(value: str) -> float:
    if value.isascii() and value.isdecimal():
        return float(value)
    try:
        retry_at = parsedate_to_datetime(value)
    except (ValueError, OverflowError):
        return 0
    if retry_at.tzinfo is None:
        retry_at = retry_at.replace(tzinfo=UTC)
    return max(0, retry_at.timestamp() - time.time())


class HostPacer:
    def __init__(self) -> None:
        self._next_request: dict[str, float] = {}
        self._cooldown_until: dict[str, float] = {}
        self._cooldown_waited: dict[str, float] = {}

    def wait(self, url: str) -> bool:
        """Wait for this host, or defer the request if the wait exceeds two minutes."""
        host = urlsplit(url).hostname or ""
        now = time.monotonic()
        cooldown = max(0.0, self._cooldown_until.get(host, now) - now)
        waited = self._cooldown_waited.get(host, 0)
        if waited + cooldown > _COOLDOWN_BUDGET:
            return False
        delay = max(cooldown, self._next_request.get(host, now) - now)
        if delay > 0:
            time.sleep(delay)
        self._cooldown_waited[host] = waited + cooldown
        self._next_request[host] = time.monotonic() + _REQUEST_INTERVAL
        return True

    def observe(self, url: str, status: int, headers: Message) -> None:
        """Honor cooldowns on throttled and temporarily unavailable hosts."""
        delay = 0.0
        if status in {408, 429} or 500 <= status < 600:
            delay = _retry_after(headers.get("Retry-After", "").strip())
        if status == 429 or headers.get("X-RateLimit-Remaining") == "0":
            reset = headers.get("X-RateLimit-Reset", "").strip()
            if reset.isascii() and reset.isdecimal():
                delay = max(delay, float(reset) - time.time())
            if delay <= 0:
                delay = 60
        if delay > 0:
            host = urlsplit(url).hostname or ""
            self._cooldown_until[host] = max(
                self._cooldown_until.get(host, 0), time.monotonic() + delay
            )
