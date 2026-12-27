#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Add the owner's Signed-off-by to the kernel patches a branch of this fork adds.

Run by .github/workflows/sign-off.yml, which only the owner starts, by hand. The
owner certifies the Developer Certificate of Origin (https://developercertificate.org)
with that tap. No agent runs this for them.

Environment: BRANCH (kernel-... or "all"), OPEN (for "all": the branches with an open
pull request, one a line), REMOTE (default origin). Each branch gets one new commit;
nothing is amended and nothing is force-pushed.
"""

import os
import re
import subprocess
import sys

NAME = os.environ.get("SIGN_NAME", "Bryson Faggart")
EMAIL = os.environ.get("SIGN_EMAIL", "10244083+brysonwf@users.noreply.github.com")  # personal-data: ok
LINE = "Signed-off-by: %s <%s>" % (NAME, EMAIL)
REMOTE = os.environ.get("REMOTE", "origin")
BRANCH_RE = re.compile(r"kernel-[a-z0-9-]+")
PATCH_RE = re.compile(r"kernel/patches/[0-9]{4}-[^/]+\.patch")
TRAILER_RE = re.compile(r"[A-Z][A-Za-z-]+: \S")


def git(*args):
    return subprocess.run(
        ("git",) + args, check=True, stdout=subprocess.PIPE, encoding="utf-8"
    ).stdout


def say(text):
    print(text, flush=True)
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as f:
            f.write(text + "\n\n")


def sign(text):
    """The patch with the line after its last trailer; None if it is there already."""
    head, sep, rest = text.partition("\n---\n")
    if not sep:
        raise ValueError("no '---' line after the message")
    if "\nFrom: %s <%s>\n" % (NAME, EMAIL) not in head:
        raise ValueError("not written by %s, so its author has to sign it" % NAME)
    lines = head.rstrip("\n").split("\n")
    if LINE in lines:
        return None
    if not TRAILER_RE.match(lines[-1]):
        lines.append("")
    return "\n".join(lines + [LINE]) + sep + rest


def subject(text):
    m = re.search(r"^Subject: (?:\[PATCH[^\]]*\] )?(.*(?:\n .*)*)", text, re.M)
    return m.group(1).replace("\n", "") if m else "?"


def do_branch(branch):
    """Sign the patches of one branch and push it."""
    git("fetch", "-q", REMOTE, "+refs/heads/%s:refs/remotes/%s/%s" % (branch, REMOTE, branch))
    ref = "%s/%s" % (REMOTE, branch)
    git("checkout", "-q", "--detach", ref)
    added = git("diff", "--name-only", "--diff-filter=A", "%s/main...%s" % (REMOTE, ref))
    signed = {}
    for path in filter(PATCH_RE.fullmatch, added.split("\n")):
        with open(path, encoding="utf-8", newline="") as f:
            text = f.read()
        try:
            new = sign(text)
        except ValueError as e:
            raise SystemExit("%s: %s: %s" % (branch, path, e)) from None
        if new is not None:
            signed[path] = (new, subject(text))
    if not signed:
        say("%s: nothing to sign (no patches of its own, or all are signed)" % branch)
        return
    for path, (new, _) in signed.items():
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write(new)
    git("add", "--", *signed)
    titles = ["- %s %s" % (os.path.basename(p)[:4], s) for p, (_, s) in signed.items()]
    what = "%d patch%s" % (len(signed), "" if len(signed) == 1 else "es")
    message = "kernel: sign off %s\n\n%s\n\n%s\n" % (what, "\n".join(titles), LINE)
    git("-c", "user.name=" + NAME, "-c", "user.email=" + EMAIL, "commit", "-q", "-m", message)
    git("push", "-q", REMOTE, "HEAD:refs/heads/" + branch)
    say("%s: signed %s\n\n%s" % (branch, what, "\n".join(titles)))


def main():
    want = os.environ.get("BRANCH", "").strip().lower()  # phones write "All"
    if want == "all":
        branches = [b for b in os.environ.get("OPEN", "").split() if BRANCH_RE.fullmatch(b)]
        if not branches:
            raise SystemExit("No kernel-* branch has an open pull request.")
    elif BRANCH_RE.fullmatch(want):
        branches = [want]
    else:
        raise SystemExit("The branch has to be 'all' or a name like kernel-dwc3-suspend.")
    git("fetch", "-q", REMOTE, "+refs/heads/main:refs/remotes/%s/main" % REMOTE)
    failed = 0
    for branch in sorted(set(branches)):
        try:
            do_branch(branch)
        except (subprocess.CalledProcessError, SystemExit) as e:
            say("FAILED, not signed: %s: %s" % (branch, e))
            failed += 1
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
