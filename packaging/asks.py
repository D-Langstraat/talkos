#!/usr/bin/env python3
"""Ask a running TalkOS what people really said, and count what comes out right.

    packaging/asks.py [file] [--model]

The list is talkos-core/tests/everyday_asks.tsv. The tests try the lines that
need no model. This tries all of them, or with --model only those that need
one, against the service and the model on this computer. Things really open and
settings really change, so use an account or a virtual machine for testing.
"""

import json
import os
import re
import socket
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
LIST = os.path.join(HERE, "../talkos-core/tests/everyday_asks.tsv")
# An answer that sends people away or says that nothing came of it.
MISSES = re.compile(r"not sure what you meant|isn't running|didn't do that|don't know how yet", re.I)


def main():
    names = [a for a in sys.argv[1:] if not a.startswith("--")]
    only_model = "--model" in sys.argv
    runtime = os.environ.get("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}")
    line = socket.socket(socket.AF_UNIX)
    line.connect(os.path.join(runtime, "talkos.sock"))
    talk = line.makefile("rw", encoding="utf-8")

    def ask(message):
        talk.write(json.dumps(message) + "\n")
        talk.flush()

    ask({"hello": {"cwd": os.path.expanduser("~")}})
    json.loads(talk.readline())
    right, wrong = 0, []
    for entry in open(names[0] if names else LIST, encoding="utf-8"):
        entry = entry.rstrip("\n")
        if not entry or entry.startswith("#"):
            continue
        said, wanted, model = (entry.split("\t") + ["", ""])[:3]
        if only_model and not model:
            continue
        started = time.time()
        ask({"say": said})
        while True:
            answer = json.loads(talk.readline())
            if "reply" in answer:
                break
        reply = answer["reply"]
        shown = f"{reply['text']} {reply.get('details') or ''}".lower()
        # What ran isn't visible from here, only that it says it opened.
        if wanted.startswith("runs: "):
            good = "open" in shown
        else:
            good = any(w.lower() in shown for w in wanted.split("|"))
        good = good and not MISSES.search(shown)
        right += good
        if not good:
            wrong.append(said)
        text = " ".join(reply["text"].split())
        print(f"{'ok ' if good else 'NO '} {time.time() - started:5.1f}s  {said}\n              {text[:300]}", flush=True)
        if reply.get("asks"):
            ask({"say": "no"})
            while "reply" not in json.loads(talk.readline()):
                pass
    print(f"\n{right} of {right + len(wrong)} are right.")
    for said in wrong:
        print(f"  not right: {said}")


if __name__ == "__main__":
    main()
