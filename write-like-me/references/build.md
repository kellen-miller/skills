# Building, Refreshing, and Testing Voice Data

Read this when `~/.agents/voice/profile.md` is missing, or when the user asks
to rebuild, refresh, or test their voice. Everything here is read-only on the
source: never send, react to, or change a message while collecting.

Ask the user before reading their messages, and say what window and which
sources you will read.

## Collect

The best source is text the user typed themselves in the medium the drafts
are for. Real chat messages for chat drafts. Sent email is second best.
Transcribed speech is a poor source for typed voice: people speak in a
different register than they type, and a cleaned-up transcript carries the
voice of whatever cleaned it.

With a chat connector, search for messages from the user, one pass per
channel type (1:1 DMs; group DMs and private channels; public channels),
newest first, with surrounding context. Collect a few hundred. Write each to
`~/.agents/voice/raw/<source>.md`:

```
### 2026-12-04 | DM with Sam Reyes | reply
ctx: Sam Reyes: <the message being answered, up to 300 characters, or "none">
msg:
> <the user's message, each line prefixed with "> ">
```

The third field is `reply`, `opener`, or `followup` (continuing the user's own
previous message).

- Copy the user's text character for character. Typos, missing apostrophes,
  lowercase starts, and emoji codes are the data. Reduce link markup to its
  label.
- Skip messages that are only a link, a file, a code block, pasted output, or
  one emoji.
- Skip messages about health, family, pay, equity, HR, or legal matters.
  Replace phone numbers, addresses, and credentials with `[redacted]`.
- Mark a message `ai?: likely` under its header when it reads as generated or
  pasted from an assistant: long, evenly structured, bold headers, tidy
  bullets, formal beside the user's other messages.

Collection fills the context window with search output. Delegate each pass to
a subagent that writes the file and reports only counts.

## Exclude Generated Text

Drop every `ai?: likely` message, and any long message with several bullets
or numbered items or an em dash that the user's short messages never contain.
Generated text left in the corpus becomes the voice. When unsure, show the
user the message and ask whether they typed it.

## Bucket Into Registers

Group by reader, not topic. Start from these four and merge or split by what
the numbers show:

- DMs with the people the user messages most
- DMs with everyone else, and group DMs
- The user's own team channels
- Channels shared with other teams: incidents, help channels, announcements

Measure each bucket: median and 90th-percentile length in words, share that
start lowercase, share of one-line messages that end with a period, share
with `!`, with an emoji, with laughter words. Keep two buckets apart when
these differ; merge them when they do not. Pooling registers averages the
voice away. Write each to `samples/<register>.md` without the date.

Before bucketing, move about ten varied threads to `eval/holdout.md`: a mix
of registers, of replies and openers, of one-liners and longer answers.

## Write the Profile

`profile.md` has three parts.

1. The register table: when each applies, its sample file, and its measured
   numbers.
2. What the user does. Each rule cites a count or a verbatim message from the
   corpus. Mark a rule that rests on a handful of messages as provisional.
3. What the user never does, checked against the corpus. Include the
   generated-text habits the corpus has none of. Leave out any the user really
   has: if they use dashes, dashes stay.

Show the profile to the user and let them strike or correct rules. Their
corrections outrank the counts.

## Test

For each held-out thread, write the intent as plain facts: what the user
wanted to say, with no wording from their real message.

1. Give a fresh subagent only the situations and intents, with no voice data,
   and collect its drafts. This is the baseline.
2. Give another fresh subagent the same situations and intents plus this
   skill, and collect its drafts.
3. Put baseline, skill draft, and the real message side by side. Compare
   capitalization, end punctuation, length, word choice, and anything added
   that the intent did not contain.
4. For the final word, show the user the skill draft and their real message
   unlabeled and in random order, and ask which is theirs.

Turn a few baseline drafts into `pairs.md` entries: situation, intent, the
generic draft, what the user sent, and why they differ. Take a thread out of
the holdout once it becomes a pair.

## Refresh

A voice moves. On request, or monthly, collect the last 90 days, add the new
messages to the samples, and re-measure. Report what changed and keep every
rule the user added by hand. If most recent messages were written with an
assistant, say so and do not refresh from them.
