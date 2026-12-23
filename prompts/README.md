# Operator prompts

Copy everything below the selected template's first heading, including
its subsections. These versioned templates do not update a running session
or grant access to this directory.

## Development

Use [Goal](goal.md) for the full rewrite. Set it as the persistent goal
where supported. Resume an existing goal only if it contains the current
instructions. Otherwise replace it with the current text. After a context
reset the agent must reload the source even if HEAD is unchanged.

The repository owns the detailed procedure in
[context.md](../docs/engineering/context.md). On a new checkout check the
local hook setup there before starting. Goal and Recovery both authorize
local commits and continuing development.

## Independent review

1. Pause the writer and wait for builds to stop changing the reviewed
   tree or image. Keep only one writer active.
2. Start a fresh session without a development goal and paste
   [Audit](audit.md). The default scope is five engineering commits.
   Append a range, subsystem or dependency ID to override it.
3. Read the report. For a read-only review, stop here. To authorize repair
   **and continued development**, paste [Recovery](recovery.md) in that
   review session. For repairs only, explicitly limit the scope and ask it
   to stop after verification.
4. Keep the previous writer paused during recovery. If switching sessions,
   supply the audited revision, configuration, finding IDs and evidence.
   If the review session takes over permanently, set the current Goal there.
   Recovery alone does not change the harness goal.

Keep credentials and private data out of these tracked files.
