# WORKFLOW.md

The workflow I prefer is that the agent who has access to the `anarlog-staging` should spot the note the user asks about, read its content, generate a `Markdown` file in the user's google drive, then send the note link to the slack channel that the user prefer.

## Drive note structure

Split lab meeting notes into topic sections, for example:

- Lab business (announcements, scheduling, equipment such as the Andor Dragonfly)
- Paper discussion (the paper title and citation, then the points raised)
- Research updates
- Action items

Use only the sections the meeting covered. Correct names and terms against the lab member list and the paper before writing.

## Slack message format

Each Slack post contains, in this order:

1. Meeting title
2. Meeting date
3. File path, relative to the `HeemskerkLabFiles` Drive folder (for example `Stan/Notes/2026-12-04 Untitled note.md`)
4. File link

Sign the message as "claude on-behalf of Stan".
