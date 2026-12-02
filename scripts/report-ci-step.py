#!/usr/bin/env python3
"""Stream a hosted CI command and annotate its first actionable failure details."""

from collections import deque
import os
import re
import subprocess
import sys


DIAGNOSTIC = re.compile(
    r"^(?:error(?:\[|:)|Error:|fatal:|(?:ValueError|RuntimeError|OSError):"
    r"|(?:= note: )?(?:rust-lld|ld(?:\.lld)?|/usr/bin/ld|collect2):"
    r"|thread .* panicked at |assertion |left:|right:)"
)


def main():
    """Return the child's status and attach bounded, escaped diagnostics on failure."""
    command = sys.argv[1:]
    last_cargo = None
    first_diagnostics = []
    diagnostics = deque(maxlen=12)
    panic_detail = False
    environment = dict(os.environ, CARGO_TERM_COLOR="never")
    with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True, errors="replace", env=environment) as process:
        for line in process.stdout:
            print(line, end="", flush=True)
            line = line.strip()
            if line.startswith("+ cargo "):
                last_cargo = line
            if DIAGNOSTIC.match(line) or (panic_detail and line):
                if len(first_diagnostics) < 6:
                    first_diagnostics.append(line[:800])
                else:
                    diagnostics.append(line[:800])
            elif line.startswith("test ") and line.endswith(" ... FAILED"):
                diagnostics.append(line[:800])
            panic_detail = line.startswith("thread ") and " panicked at " in line
        result = process.wait()
    if result:
        message = "\n".join([last_cargo or " ".join(command), *first_diagnostics, *diagnostics])
        escaped = message.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
        print("::error title=CI command failed::" + escaped, flush=True)
    return 128 - result if result < 0 else result


if __name__ == "__main__":
    sys.exit(main())
