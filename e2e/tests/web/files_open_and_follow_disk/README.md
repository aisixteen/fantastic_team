# web/files_open_and_follow_disk (free)

A person looks at the team folder's files on the team page: the team's own binary on its shipped
setup and its rights, no record written by a test, a real Chrome, real files on the disk. The page is used as it
opens (the `fit` view: one agent fills the pane).

Start: a new folder holding `notes.txt`, `more.txt`, `pic.png` (40x30, red), `brief.pdf` (one blue page) and
`docs/plan.md`; the team is started in it and the page opened.

Checks:

1. the page opens in `fit`; the Files switch lists the folder's files;
2. a click on `notes.txt` opens it: its text fills the pane;
3. `notes.txt` rewritten on disk shows, with no reload;
4. a click on `pic.png` draws the picture (its own size and colour);
5. another picture written over it (60x20, blue) is drawn, with no reload; removed, the view says so;
   written again, it is drawn again;
6. a touchpad's pinch over the picture makes it twice as large and leaves the page as it is; another
   picture written over it is drawn at that zoom; pinched back, it has the size it opened at;
7. a click on `docs` opens the folder in place, a click on `docs/plan.md` shows it rendered;
8. a click on `brief.pdf` draws it: the blue of its page is on the screen; a touchpad's pinch over it
   zooms it (Chrome's own viewer does), not the page; rewritten in green, the green;
9. a file made on disk is listed, with no reload, and opens;
10. `notes.txt` clicked again shows the view it already has (one view per file);
11. a file's open button (↗) opens it as the click does;
12. a click on the lead shows its chat again;
13. the page logged no error.
