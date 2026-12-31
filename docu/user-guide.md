# User guide

What one sees and does in idp, page by page. The first part is for everybody with an account, the second for administrators. Setting idp up is
another matter: [deployment](deployment.md), or [a quick try](try.md) on your own computer.

- For everybody: [signing in](#signing-in) · [your account](#your-account) · [the way back in](#the-way-back-in) ·
  [keys and agents](#keys-and-agents) · [looks](#how-idp-looks)
- For administrators: [overview](#overview) · [people](#people) · [groups](#groups) · [programs](#programs) · [roles](#roles) ·
  [rules](#rules) · [why not?](#why-not) · [outposts](#outposts) · [log, settings, health](#log-settings-health)

## Signing in

![Signing in: a pass shows the way from you over idp to the program](images/signin.webp)

A program sends you here, and the pass shows where it goes on to. Three ways lead in:

- **A passkey**: finger, face or PIN of your device. The best way, because a false page cannot use it. If you have one, your password alone
  opens nothing any more.
- **E-mail and password**, and then a code if you have an authenticator app.
- **Google**, if your administrator has set it up and you have linked your Google account.

At the bottom stands the address at which this service always is. If the address bar says something else, it is not this page.

The second program does not ask again: you are signed in at idp already.

**The first time** you come with an invitation by mail. It asks for a code that is sent to the same address, a name and a password of at least
15 characters. A sentence is easier to remember than signs.

## Your account

*User menu → Account.*

![The account page with the map of where one is signed in](images/account.webp)

| Part | What you can do |
|---|---|
| The pass | your name, photo and main address. It says *Protected* once your password alone does not open the account |
| Where you are signed in | each line is a browser, each stop a program. Press a stop to sign out of that program, or *Sign out* at the end of a line for the whole browser. A stop on two lines means: signed in from both |
| How you sign in | add a passkey or an authenticator app, change the password. With the first of them come ten recovery codes: print them, or keep them where you keep your passwords |
| Keys and agents | what works in your place ([below](#keys-and-agents)) |
| Your name and addresses | several addresses are possible; programs know you by the main one, unless you choose another for one of them. *Your language* is for programs that speak it. *What you are told* leads to [what comes, and how](#what-you-are-told) |
| What happened | every sign-in and every change, with time and address. Something you do not know? Change your password: that signs out everybody else |

What matters most, idp lets you do only if you have signed in within the last 15 minutes. Otherwise it asks once more.

## The way back in

*Cannot sign in?* below the sign-in sends you a link.

- Without a passkey and without an app, the link is enough for a new password.
- With one of them you also need a recovery code or a code of the app. Without this, whoever reads your mails would have your account.
- Nothing left of it all? An administrator can let you begin anew, and should know for certain that it is you.

A new password by this way signs you out everywhere and ends all your keys.

## What you are told

The bell shows what happened: a new browser, a new key, an answer, an agent that asks you for something. *Mark all as read* sets it back; what waits for
your answer stays until it has one.

![The bell with what is new](images/bell.webp)

By mail comes only what is urgent, and one mail a day with the rest. *Account → What you are told* changes that for each kind, and says which of your
addresses the mails go to. Whatever changes the way into your account always comes by mail, at once and to all your addresses: whoever got into it would
switch that off first. If you change several things in a row, one mail tells them all, a few minutes later.

The programs you use stand on the same page, each with its own settings. What you change there counts in the program at once. A grey one is not reached at
the moment; try again later. *Quiet everywhere* leaves only what is urgent, in idp and in all of them that are reached. *One address for everything* lets idp and your programs use the same one of your addresses, without choosing it for each.
[More](notifications.md).

Some programs show their news on your phone or in your browser as well, also when no page is open. For them there is a column *On devices*. Signing a device up
is done in the program itself; a link leads there.

![The settings of a program among the others, on the page of idp](images/ways.webp)

## Keys and agents

*Account → Keys and agents.* A script, or an agent such as Claude, can work in your place in the programs that allow it. It never can do more
than you, and you choose how much less.

![An app asks whether it may work in somebody's place](images/agent.webp)

An app that connects itself sends you to this page. Look at two things before you say yes: did you start this yourself just now, and is the
host in the title where the app comes from? For a script you make a key yourself. More: [keys and agents](agents.md#for-you).

## How idp looks

*Account → How idp looks.* Four looks, six colours, light, dark or like the system. It is kept in the browser, also for signing in.

![The account page in the four looks](images/looks.webp)

## Reporting a problem

*User menu → Report a problem*, if your administrator has set it up. A picture can go along, and the dialog shows word for word what else does.
The answer stands at the bell and comes by mail. [More](reports.md).

# For administrators

*User menu → Administration.* It opens only with a passkey or an app, and asks for it once more if the last time was longer ago. An
administrator can administer everything; there are no smaller ones yet.

## Overview

![The overview with the map of who may use what](images/overview.webp)

The pass on top says whether something needs you, and *Worth a look* below says what: a backup that is late, a program that nobody may use, a role that ends soon. On
the map each line is a group, and each stop a program it may use. Press a stop to change it, or a free place to let the group in. The line *Programs* shows
where programs work by themselves.

## People

![The list of people, with their groups and open invitations](images/people.webp)

*Invite* sends a link that works for two weeks. Choose the groups right there, and whoever comes finds everything ready. *Password only* means that
neither passkey nor app protects the account.

![The page of one person: groups, rights, ways to sign in](images/person.webp)

On the page of a person stand their groups, what they may do in each program **and through what**, and how they sign in. *Suspend* signs them out
everywhere and keeps everything for the day they come back. *Remove* can be undone for 30 days.
Then the account is gone for good, and the programs clear up. If one of them does not, the overview [says so](programs.md#gone-for-good).

## Groups

A group is a list of people with a name. Give programs and roles to groups rather than to single people: a new member then gets all of it at once, and
whoever leaves the group loses it at once.

## Programs

![The programs, each with who may use it](images/programs.webp)

*Add a program* knows two ways:

- **It connects itself**: a program with idp-kit gets one line, or asks for itself and shows a code that you type in here.
- **By hand**: for everything else that speaks OpenID Connect. idp shows what to enter there.

Nobody may use a new program until you say who. Step by step: [programs](programs.md).

## Roles

A program with idp-kit can say what can be done in it, and then the roles stand on its page, with who has them and why.

![The page of a program: who may use it, and who has which role](images/roles.webp)

![Giving a role, with what changes by it](images/give.webp)

*Give a role* shows first who will be able to do what they could not do before. A role can end by itself on a day, and the reason that you write stands beside
it later. What a program brings can be put together anew in roles of your own.

If a new version of a program gives somebody more than before, it waits for your yes. Until then the version before counts.

**A program can have a role, too**, for what it does by itself, such as a summary every night: choose it under *Who*. It needs no key of a person for that. Its own page then says what it
may do elsewhere, and when it last did. Remember that whoever may use this program can see there what it fetches. [More](programs.md#a-program-in-another-one).

## Rules

Roles give, rules only take away: "exports only from home", "administering only with a passkey". A rule holds for all of its people, whatever roles they have.

![A rule, in words, with what changes by it](images/rule.webp)

The page says the rule in one sentence, and in which programs it holds. [How rights work](permissions.md).

## Why not?

![The answer to why somebody can write pages](images/why.webp)

Somebody cannot do something, or can and should not? Choose person, program and action; a program that works by itself can stand in place of the person. The answer names every step in the order in which the program decides,
and the role or rule that makes the difference.

## Outposts

An outpost stands beside the reverse proxy and asks for the sign-in in front of pages that have none. Give it a name, start it with the line that
idp shows, and say which hosts it guards. Each of them is then a program like all others. [Setting one up](outposts.md#setting-one-up).

## Log, settings, health

- **Log**: everything that somebody did, for as long as the [data rules](accounts.md#audit-log) say. Its entries are sealed one after the other, so that
  a missing one is noticed.
- **Settings**: the name of your service, whether anybody may open an account, how long mails about changes wait for more, Google, a test mail.
- **Health**: whether backups, mails, disk and keys are as they should be, and what to do if not. If you have two instances, both stand here.

![The page Health](images/health.webp)
