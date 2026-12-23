# web/lead_shows_files_and_gives_rights (free)

What the person asks the lead for, the lead does itself while the team runs and the page is open: it
sets the folder the page's file list shows, and it gives an agent it started a right that agent
missed. The team's own binary on its shipped setup and rights, a real Chrome, a scripted lead.

Start: `all/project/plan.md`, and beside it the team's folder `all/team`.

Checks:

1. the team started in its own folder: the lead points `files` at `../project`; refused at the
   write (`update_agent`), and the refusal says how the person widens the work folder (`--workdir`);
2. the same team started once with `--workdir all --statedir all/team/.fantastic`: the page's file
   list shows the project beside the team's folder;
3. the lead points `files` at `project`: the open page's list shows that folder, with no reload, and
   follows it (a file made there is listed);
4. an `issue_writer` (its bundle's rules give it no exec) is told to run a command: refused, with
   what it lacks named, and it tells the lead;
5. the lead reads the agent's lines (`reflect`), writes them back whole with `run` on `worker_exec`
   added (`update_agent`), and tells the agent: its next command runs, with no restart;
6. the page logged no error.
