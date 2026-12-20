# task/kill_mid_pr_create (free)

Team #450, a call repeated after a kill: the lead opens a draft pull request through the github
connector (`pr_create`), the team is killed with SIGKILL once the fake forge has recorded the
`POST /pulls` and the records the setup wrote (the provider's endpoint, the connector's forge and
repo, the lead's model) are on disk (the kernel writes a record behind its reply to the update; a file event ends that
wait), and started again from the same folder; the lead then makes the same `pr_create`,
as a lead whose pass was cut by the kill does.

Asserts: the forge got exactly one `POST /pulls`; the repeat answered the same pull request number
(the connector's repeat check found the open pull request of the branch); the team came back from
its folder after the kill.
