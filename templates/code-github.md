<!-- template: code-github
field REPO
field ISSUE
field BRANCH
field BASE=main
field CHECK
-->
# {{TITLE}}

_Task kind: code-github · written {{DATE}} by {{AUTHOR}}._ Change code in `{{REPO}}` for issue #{{ISSUE}} and deliver it committed on its branch; your lead pushes it and opens the draft pull request.

## Rules — read first
- Do only what this task says. Change only the files it names; never touch anything outside your worktree.
- Run commands with your exec tool; read and change files with your files tool. Read a file before you edit it.
- Never write a real key, token or password into any file, command or message. A test that needs one builds a fake one from pieces at run time.
- Do not push: your lead does, and opens the pull request. Never commit on `{{BASE}}`, never merge.
- In the commit message and the pull request text write `For #{{ISSUE}}`. Never write "close", "fix" or "resolve" next to an issue number: GitHub would close the issue on merge.
- The same failure after two honest fix attempts: stop, and hand the task back as failed with the step, the error and your diagnosis.

## The cycle (do all of it, in order)
1. **The issue.** Read issue #{{ISSUE}} of `{{REPO}}` whole: your lead's message holds its text; if it does not, ask your lead for it.
2. **Worktree.** Your lead's message names your worktree (WT), on branch `{{BRANCH}}`, made from `{{BASE}}`; if it names none, ask your lead for it. Work only inside WT.
3. **Read, change, test** — the task below.
4. **Check.** In WT run `{{CHECK}}`. It must pass. Fix what fails, then run it again.
5. **Commit** in WT with the message the task gives.
6. **Report** to your lead in one short paragraph: the branch, the commit, the files changed, the tests added, what `{{CHECK}}` said. Add what the pull request needs: the title the task gives, and a text that starts with `For #{{ISSUE}}.` and says what changed and how it was checked.

## The task
<!-- WRITE: why the change is needed, in one or two sentences. -->

**Read first:**
<!-- WRITE: the files to read, with paths relative to WT, and what to look for in each (a function, a line range). -->

**Change:**
<!-- WRITE: each change exactly: the file, the function or line, the new code or its precise behaviour, every message text. -->

**Tests:**
<!-- WRITE: each new test: its name, its file, what it sets up and what it asserts. -->

**Commit message:** <!-- WRITE: one line, then an optional paragraph. -->

**PR title:** <!-- WRITE: one line, ending with (#ISSUE). -->
