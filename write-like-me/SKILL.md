---
name: write-like-me
description: >-
  Use when drafting a chat reply, DM, thread response, short email, or other
  short message the user will send under their own name; when the user asks
  for text to sound like them or says a draft sounds like AI and not like
  them; or when they want to build, refresh, or test their personal voice
  profile.
---

# Write Like Me

Draft short messages in the user's own voice from their real messages. The
samples are the voice. A description of a voice ("casual, direct") fits a
hundred people, so draft from what this person actually sent in the same kind
of situation.

Draft only. Never send, post, or schedule a message. If the user asks for the
draft to be placed in the messaging app, use a draft tool, never a send tool.

## Voice Data

The user's voice lives outside any repository, in `~/.agents/voice/`:

| File | Holds |
| --- | --- |
| `profile.md` | Registers, measured habits with quotes, and the never list |
| `samples/<register>.md` | Verbatim messages for one register, each with the message it answered |
| `pairs.md` | Generic drafts beside what the user really sent, with the reason they differ |
| `eval/holdout.md` | Real threads kept out of the samples for testing |
| `raw/` | The collected corpus |

If `profile.md` is missing, read [references/build.md](references/build.md)
and build the voice data first. Read it too when asked to refresh or test the
profile.

## Draft

1. **Get the situation.** Read the message or thread being answered, where it
   was posted, and who it is to. Get what the user wants to say. If they have
   not said, ask; do not decide their position for them.
2. **Pick the register** from the table in `profile.md`, by channel and
   recipient.
3. **Read `samples/<register>.md` and choose the five closest samples.** Match
   on situation: reply, opener, or follow-up; acknowledging, asking,
   answering, or posting a link; and how well the user knows the reader. Do
   not match on topic. Then read `pairs.md`.
4. **Write the draft as those five would have been written.** It carries the
   user's intent and nothing else: no greeting, thanks, reassurance, or
   summary the intent did not contain. Its length is the length of the five
   samples. If those are one line, the draft is one line. The draft is one
   message. It becomes two only when the intent holds an afterthought and the
   five samples include follow-up messages.
5. **Check the draft against the samples.** Put it next to the five. For each
   of capitalization, end punctuation, sentence shape, word choice, and
   length, the draft does what most of the five do. Remove anything on the
   profile's never list.
6. **Return the draft** in a code block, one block per message, with nothing
   around it except a line naming any `[placeholder]`.

A fact the draft needs and nobody supplied becomes a `[placeholder]`: a date,
a number, a name, a commitment. Never invent one.

## Habits Are Frequencies

The profile gives each habit a rate. A habit seen in one message in ten
belongs in about one draft in ten. A draft that uses every habit at once is a
caricature, and it is as wrong as a polished one.

A word or habit from the profile goes in a draft only when it appears in the
five chosen samples. The profile lists habits across every register; a word
the user types to a close teammate may never appear in a message to a
stranger.

Never manufacture typos. Never copy a sample's content into a draft.

## Learn

When the user rewrites a draft, or sends something different from it, add the
situation, the draft, their version, and the reason they differ to
`pairs.md`. When the same correction shows up a second time, propose it as a
rule for `profile.md`, quoting both instances, and add it once the user
agrees. A rule without a quote or a count from the user's own writing does
not go in the profile.

## Common Mistakes

| Mistake | Fix |
| --- | --- |
| Tidying the draft: capitals, full sentences, final periods | The samples decide, not grammar |
| Adding thanks, a greeting, or a closing line | Only what the intent contained |
| Using one register's samples for another | A DM to a close teammate and a post to another team's channel are different voices |
| Drafting from `profile.md` without opening the samples | The rules summarize; the samples are the source |
| Answering more than was asked | One short message is the common case |
