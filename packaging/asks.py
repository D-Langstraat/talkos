#!/usr/bin/env python3
# ============================================================================
# File: packaging/asks.py
# Module: Ask Real Questions (test tool)
# ----------------------------------------------------------------------------
# PURPOSE
# --------
# Sends a list of sentences that people really said to a running TalkOS and
# counts how many answers come out right.
#
#   - It is a client of the TalkOS service: one line of JSON goes each way
#     over the socket "talkos.sock" in the user's runtime folder.
#   - The list is a table with tabs: the sentence, what has to be in the
#     answer, and a mark when a model is needed.
#   - Limit: it judges only by the words of the answer. It can not see which
#     command ran.
#   - It is not part of the package and does not run in the automatic tests.
# ============================================================================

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

# Asks every line of the list, prints each answer with its time, and ends with a
# count of the right ones. It takes its input from the command line: a file
# name, and --model for only the lines that need a model.
def main():
    names = [a for a in sys.argv[1:] if not a.startswith("--")]
    only_model = "--model" in sys.argv
    runtime = os.environ.get("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}")
    line = socket.socket(socket.AF_UNIX)
    line.connect(os.path.join(runtime, "talkos.sock"))
    talk = line.makefile("rw", encoding="utf-8")

    # Sends one message to the service. `message` is a dictionary, and it goes
    # out as one line of JSON. The answer is read by the caller.
    def ask(message):
        talk.write(json.dumps(message) + "\n")
        talk.flush()

    ask({"hello": {"cwd": os.path.expanduser("~")}})
    # The service greets back with one line. It is read here so that it is not
    # mistaken for the answer to the first question.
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
        # While it works, the service also sends lines about its progress. Only
        # the one with "reply" in it is the answer.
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
        # A question that stays open would take the next line of the list as its
        # answer. So it gets a "no", and the reply to that is thrown away.
        if reply.get("asks"):
            ask({"say": "no"})
            while "reply" not in json.loads(talk.readline()):
                pass
    print(f"\n{right} of {right + len(wrong)} are right.")
    for said in wrong:
        print(f"  not right: {said}")

if __name__ == "__main__":
    main()

# END OF FILE
