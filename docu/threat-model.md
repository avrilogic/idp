# Threat model

idp is the most rewarding target of everything it protects: whoever owns it, owns
every service. This page comes before the design; the other pages point here.

## What is worth attacking

| | Asset | Worst case |
|---|---|---|
| A1 | Passwords while they are typed | used here and wherever else the person uses them |
| A2 | Factors at rest: password hashes, TOTP seeds, upstream secrets | offline guessing, second factor void |
| A3 | Signing keys (ID tokens, events) | forged statements of idp |
| A4 | Sessions, at idp and at services | being somebody |
| A5 | Roles, rules, manifests, and the groups that carry them | getting more rights quietly |
| A6 | The mailbox | resets |
| A7 | Audit log | hiding all this |
| A8 | idp being there at all | nobody gets in, or somebody opens an emergency door |

## Who

| | Attacker | Can |
|---|---|---|
| E1 | Anybody on the internet | call every public endpoint, register if open, send mail |
| E2 | A person with an ordinary account | the same, signed in |
| E3 | A tenant admin of another tenant | configure services, manifests, upstream providers there |
| E4 | A compromised service | everything the service may do, reads what is typed into it |
| E5 | A compromised outpost or reverse proxy | sees and changes traffic of the apps behind it |
| E6 | A compromised edge machine | sits between internet and idp, may be able to get certificates for idp's name, or to change where other proxies send its traffic |
| E7 | A thief of a database dump or backup | reads everything stored, offline |
| E8 | An agent or script with a key | acts fast and may follow planted instructions |
| E9 | Somebody with root on idp's machine, or on one that ends TLS for its public name | everything; **out of scope**, see the end |
| E10 | Any project's build job in the same CI | may be able to push an image under idp's name; where the CI runs on idp's machine with a privileged Docker, may break out to root there |

## Threats and answers

Phase = where it is built. "Remains" is what we accept.

### Keys and tokens

| # | Threat | Answer | Remains | Phase |
|---|---|---|---|---|
| T1 | **ID token key stolen.** Forged tokens for anybody | Tokens are taken only from idp's own answer to a code; own services also need the announcement, signed with another key and fetched from idp ([confirmed-sign-in](confirmed-sign-in.md)). `idp keys rotate --now` drops the key; the kit reloads key sets on an unknown key id and every 5 min | a finished program that accepts tokens from the browser | 1, 2 |
| T2 | **Events key stolen** | an event is only read from the answer to the service's own poll, over TLS, so the key alone is useless. Even with idp's place on the network too, `session-established` opens nothing without a redeemed code; what remains then is mischief: ending sessions, changing names | | 2 |
| T3 | **False rights sent to a program** | there is no key for them that could be stolen: a program fetches its bundle itself, at the internal address, over TLS that only idp's own CA can speak for; version and epoch only go up. A signature comes on the day somebody passes bundles on | whoever has idp's CA key and a place on the way | 4A |
| T4 | Token of one service used at another | `aud` is checked; access tokens for idp's API are opaque and name service and purpose; one key set per purpose | | 1 |
| T5 | Token or event confusion, `alg` games | allowed algorithms are fixed per key, never read from the token; `typ` is checked; events have no `exp`, ID tokens must have one | | 1, 2 |
| T6 | Service's own key stolen | it can fetch that service's events and bundle, and can start sign-ins, but not finish one without the browser's cookie and PKCE verifier. If it swallows events, for example the end of a session, the real service sees a missing number at its next poll and compares ([the stream](confirmed-sign-in.md#the-stream)). Revoking the key ends all of it | sees who signs in there | 2 |

### Signing in

| # | Threat | Answer | Remains | Phase |
|---|---|---|---|---|
| T7 | **Wrong redirect address** | exact comparison, no patterns; own services push the request, so the browser cannot change it; `iss` in the answer against mix-ups; "return to" inside a service is a path, never an address | | 1 |
| T8 | Code stolen or injected | PKCE, 60 s, once; a second use ends the session that came from the first; the callback needs the cookie of the browser that started | | 1 |
| T9 | **Takeover through an unconfirmed e-mail.** Somebody registers with the victim's address first, or brings a Google account with it | addresses never link accounts ([services](services.md#proof-not-resemblance)); an address belongs to nobody before its own code was typed in, and an account begins with that code, so nobody can prepare one under it. Only Google saves the code, and only for mailboxes it runs or a company manages there ([accounts](accounts.md#accounts)) | | 1, 3 |
| T10 | Guessing passwords or codes, lists of leaked passwords | one count for both, set back only by a complete sign-in; limits per account, address and service; a code from a mail that is checked before the account opens counts like any other try; common passwords refused; equal answers and equal time for unknown addresses | a good password reused elsewhere, on a plain account | 1 |
| T11 | Locking somebody out by guessing | after 100 failures password and codes rest, passkeys go on, the owner gets a mail; browsers known to the account count for themselves; a service with too many failures sends people to idp instead of closing | a plain account on a new device needs the mail link | 1, 3 |
| T12 | Phishing | passkeys are bound to idp's host, and once there is one, a password alone opens nothing. Administrative accounts must be protected. The page outside names its own host and the program that waits, by the name an administrator gave it and only to the browser that brought the request | codes and passwords can be relayed by a fake page in real time; only passkeys stop that | 1 |
| T13 | Login by somebody else's link (login CSRF), clickjacking, a script smuggled into a page | attempt bound to a cookie; `frame-ancestors 'none'`; same-origin check on every changing call; a content policy that runs only the scripts that were built in; the yes for an app is off for a second after the page appears or the window comes to the front, so no click meant for something else hits it | | 1, 6 |
| T14 | **Session cookie stolen** | `__Host-`, `HttpOnly`, `Secure`; when it is ended, own services follow within seconds, finished programs if they have back-channel logout; changes of factors, administration and whatever a service calls sensitive need a [step-up](accounts.md#step-up-once-more-for-what-matters); the device list shows it; mail on a sign-in from a new device | the thief acts as the person until somebody notices. Binding cookies to the device is on the later list | 1, 2 |
| T15 | Upstream provider taken over, or the Google account | link by subject only; linking needs a fresh sign-in and is told by mail to every address, as is every sign-in from a new browser with it; nobody can switch those mails off; what is changed may wait a few minutes for more, 15 at the most, a sign-in never; a provider never counts as the second half, so accounts with admin rights do not open with it alone; coming back by mail drops all links | the person's ordinary rights | 1 |
| T16 | Mailbox taken over | recovery by mail alone works only for plain accounts without rights; for a protected one, password or Google never count as the second half ([accounts](accounts.md#recovery)). What changes the way into the account is told to every address, whichever was chosen for mails, and choosing another one is told to all as well ([notifications](notifications.md#several-addresses)) | plain accounts | 1 |

### Services, outposts, tenants

| # | Threat | Answer | Remains | Phase |
|---|---|---|---|---|
| T17 | **Compromised service** wants into others | its sessions and tokens count nowhere else. It can neither sign people in elsewhere nor read other services' events. Its manifest is taken for itself alone, whatever it writes in it; it can describe actions, but not hand them out: if anybody would get more, it waits for an admin's yes, and the admin sees who and what | it has its own data and its own users' names and addresses | 2, 4 |
| T18 | Compromised service **collects typed passwords** | allowed per service, and only for plain accounts without rights anywhere; a service never sees a code from the app; for protected accounts the password alone opens nothing; everybody can switch it off; limits per service; a mail when the password was typed in a network that the account has not seen; whom a service calls an administrator counts only for people who were there, and is in the log | **the real price of D3**: whoever has a plain account and types there is exposed, at idp and everywhere | 3 |
| T19 | Compromised service lies about the client address, to get around limits or to use up those of others | limits count per service and per account as well; what comes through a service counts for no network outside of it | | 3 |
| T20 | **Stolen outpost** | holds for its own apps only: names, session hashes, policies, its key. No password hashes, seeds or signing keys. Removing it ends its sessions and events | until then it can play any user towards the apps behind it: it is their door | 5 |
| T21 | Outpost or service is **cut off on purpose** so that it does not hear of a revocation | freshness: sensitive after 15 min, everything after 24 h, also for API keys the service issued | those 24 h | 2, 5 |
| T22 | Client sends identity headers itself to an app behind the proxy | headers are removed on every protected host before auth, and set only from the outpost's answer; names that an app could read as one of them are refused by the outpost; no connection becomes HTTP/2 past the proxy; the app can check a signed assertion | an app that also listens on another way in; a proxy that is set up otherwise than the examples | 5 |
| T23 | Old bundle or old state played back, or an old idp comes back | `epoch` in every answer of idp, numbers in the stream, version in the bundle; they only go up, the receiver remembers the highest | | 2, 4, 5, 13 |
| T24 | One tenant reaches into another | host decides the tenant; keys per tenant; tenant in every foreign key; row level security that fails closed; a test calls every store method with a foreign id | a bug in both nets | 1 |
| T25 | Import from a service brings in wrong accounts or rights | an import creates offers, not accounts; the person proves both sides; roles are not imported, an administrator gives them | | 3, 4 |
| T26 | Malicious input in names, manifests, upstream claims | strict decoding, unknown fields refused; text is shown as text; size limits; a photo is PNG, JPEG or WebP by its first bytes, at most 200 kB, and goes to its owner alone, never as an address a browser could open; the icon of a program is a name from a list, no picture; upstream addresses are fetched only from hosts an operator allowed; the address for sign-outs is set by an administrator who confirms it, no redirect is followed and the answer is not read | an administrator can make idp call an address inside the network, with a form they cannot choose, and learn from the log whether it answered | 1, 4 |
| T37 | One person's odd data closes a service for all, by an event the service cannot store | such an event is acknowledged, logged and passed over; copies of addresses are not unique | that person's copy is out of date | 2 |
| T38 | **Leaving idp's reach**: a thief, or somebody about to be suspended, separates the account from idp | needs a fresh sign-in at idp with the strongest factor, idp sends a mail before the service has its answer, refused for suspended accounts and while idp is away | | 3 |
| T39 | Lifting a stolen session by signing in again as **somebody else** | the attempt names the expected account; the kit compares it with who comes back, and what was signed in with | | 2, 4B |
| T40 | **Rights through the back door.** Nobody "gives" them: somebody is put into a group that carries a role, invited into one, a program is opened to everybody, an own role is widened, a rule is loosened, an action is renamed onto another | one function compares who may do what before and after, for all of these ways; the administrator reads the effect, and whatever gives more to manage needs the touch for this one act; a test finds every method that writes to these tables | an administrator who confirms without reading | 4A |
| T41 | **A fence that falls over**: a rule that cannot be evaluated, or a value that is missing, and the answer is yes. AWS and Cedar both have this case ([research](permissions-research.md)) | a rule has conditions from a short list, said positively only; unknown is not met; a program refuses a bundle with anything it does not know, and gets too old rather than guess | a program that stays closed until its kit is updated | 4B |
| T42 | A program tells wrong facts: the client address, how somebody signed in, a key as if it were a person | how somebody signed in comes from idp's own token; a key never satisfies a condition about signing in; a network is met only at programs of which an administrator has said that they know the address; that a program says so itself is not enough | a compromised or wrongly set up program decides for itself anyway: it is its own data | 4B |
| T43 | The refusal helps the attacker | the person reads what is missing and who can help; rule, network and ids are only in the log and on the page for administrators | the name of an administrator | 4A |
| T44 | **Two sources of rights**, the program's and idp's: taken away here, still there | one account has one source; which one a program runs with is shown at idp; the time of comparing ends by a decision, and the page says so until then | while it compares, its own roles count | 4A |
| T45 | **Pairing key stolen** from a chat, a log, a variable ([pairing](pairing.md)) | works once, for an hour, for one program that opens nothing, and only at the internal address; can be bound to a host. If the thief was faster, the real program is refused, and the page shows an address that is not its own | an entry in the list until somebody looks | 12A |
| T46 | **A false idp** takes a program in | the line carries the fingerprint of idp's own CA, and the program compares it before it says anything about itself; a line without one is refused; in the program only an administrator who types the password again can paste one | an administrator who is given a wrong line | 12A |
| T47 | **A false program** asks to be connected under a good name, or sends its link to an administrator (known from the device grant, RFC 10027) | asking works at the internal address only and can be switched off; the code that the program itself shows cannot be skipped, and changes with whatever the program says; its address stands above its name; an address that belongs to a program gets no second one; a touch; connected opens nothing | an administrator who confirms unread **and** lets people in: their names and addresses go there | 12B |
| T48 | **A registration makes idp do something**: call an address inside, give claims, fill up. Keycloak had five such holes in 2026 | a closed list of fields; keys by value; no address is called because of it; all addresses of one origin, so the one for sign-outs, which is called once people are let in, is where they are sent anyway; nothing about claims; 8 kB; without a pairing key only those that wait are written down, 20 at most, for a day. An app of an agent is known by the address of a document, which idp must read: only once somebody has signed in, only from public addresses, at the very address that was checked, without redirects, 5 kB and 5 s, 5 times for one question and 8 at once | an administrator who lets people into a program at a wrong address (T26) | 12A, 6 |
| T49 | **What was removed comes back**: by an old pairing key, a restore, a program that asks again and again | a used key revives nothing, and there is no lasting token for a registration; a restore ends open keys and drops keys that were replaced; a removed program does not ask by itself, and whoever was refused is not shown again | | 12A |
| T50 | **A copy acts as the original**, a test system with a copy of the database | it notices that its address is not the registered one, then signs nobody in and sends no manifest; answers go to registered addresses only | whoever has the copy has the key: T6 | 12A |
| T61 | **A proof between two programs is taken on the way** and shown again ([service identity](../specs/016-service-identity/spec.md)) | 60 s, for one program, once; TLS up to the program | whoever ends TLS in between can use one in place of the program instead of passing it on. Several copies of a program, and one that has just started: once each, within two minutes | 16 |
| T62 | **A proof for one is used at another**, above all at idp: a program gets another to sign for somebody else's name (*audience injection*, RFC 10070) | the kit builds the audience from the issuer and the id in its own settings, never from an answer; idp takes its issuer as the only audience of an assertion and refuses the `typ` of a proof; programs take no assertion | an administrator who enters a wrong id | 16 |
| T63 | **A program that is broken into uses its roles in others** | only what was given to it by name, no roles for everyone; what manages needs a touch; its page lists everything it may do elsewhere; removed or connected anew, it is out within 2 s | what its roles contain, until somebody notices; where a program is cut off from idp, T21 | 16 |
| T64 | **Through one program into the other**: Bob may not read there, but he may use the program that does | the page says so before the role is given; a role that contains little | the program decides whom it shows what it has fetched; idp cannot know | 16 |
| T65 | **The identity of a program changes hands**: a stolen line for *Connect anew*, a wrong yes to one that asks with a known address, a copy of the database | the line works once, for an hour, after a touch; both pages name the roles that come along; a copy notices that it is one and signs nothing; the real program is refused and says so | whoever has the private key: T6 | 16 |
| T66 | **A program lies on idp's page about its settings**: words of idp in its mouth, a link to somewhere else, thousands of lines ([settings of programs](../specs/017-settings-of-programs/spec.md)) | everything stands under the name of the program; idp cuts lengths and numbers, takes no signs that change the direction of a text, and a link only below the address of the program; it is asked for its own accounts only, by the name that it knows them by | what it says about itself may be wrong: the page shows it, and does not vouch for it | 17 |
| T67 | **An open session makes programs silent**, or leads their mails to another address | what guards the account at a program stays with the program, which refuses to switch it off; another address needs a fresh sign-in and is told to every address; both stand in the log | everyday news of programs can be made quiet from an open session, by mail and on devices, as at the program itself | 17 |
| T68 | **A channel stays open for a program that is gone**, or one program takes all of them | a channel lives as long as its token, ten minutes; the token is looked at again every 20 s, so a removed program is out; four channels for a program, 32 questions in each, 256 KiB for a message; only at the internal address | 20 s | 17 |
| T69 | **A false *gone for good* empties accounts at programs**: it is the only thing idp says that cannot be undone there | said only of an id that idp has deleted itself, 30 days after somebody was removed, and written in the same transaction; never of one that it does not know, nor of an account that exists; signed as every event, and nothing from an older idp counts (T23). A program can hold back when there are too many at once | whoever writes into idp's database, or administers for 30 days unnoticed | 18 |
| T70 | **A deletion does not arrive**: the program fails, is too old, or an old backup brings the person back there | it stays open and is shown until the program does not name the account any more; an id that was deleted is answered with *gone* without an end ([open deletions](../specs/018-open-deletions/spec.md)) | programs that do not say what they have: somebody has to look; what a program keeps of a person without connecting it with the account | 18 |

### Machines and agents

| # | Threat | Answer | Remains | Phase |
|---|---|---|---|---|
| T56 | **An app under a false name** wants to be connected: it calls itself "Claude", and somebody has sent the link | the title and the first line name what nobody can choose, the host of its document, and then where the answer goes. The name has a line of its own; characters that nobody sees or that turn text round, and quotation marks, are taken out of it. The page asks whether one has started this oneself just now. The question belongs to one browser, for 15 minutes; it needs a fresh sign-in; a mail names the host | whoever says yes without reading. An answer to "this computer" can be taken by any program there | 6 |
| T57 | **The secret of a connected app is stolen** | the one for the program works for an hour and there alone. The one that renews it works once; if an old one comes back, the connection ends and its owner gets a mail; so does a code that is used twice. PKCE. An old one still counts for 30 s, since an answer can be lost on the way; but as soon as two that came from it are used, the connection ends as well. 60 turns an hour | a thief works until the app takes its next turn, an hour as a rule; for good if the app never does, or not for 90 days | 6 |
| T58 | **A key outlives the theft**: whoever had the browser or the password for an hour has made one for later | needs a sign-in of the last 15 minutes with the strongest factor; every new key, each that may do more and each new secret is told in idp, and by mail within a day, which nobody can switch off; a new password by recovery or by an administrator deletes all keys | somebody who only changes the password and does not look at the list; without an end such a key stays until somebody sees it there | 6 |
| T59 | **A program that is broken into keeps the keys it is shown** and uses them at others | an app gets one program only, and never another one later; a limit for each program; the page advises one key for each | a key for several programs: what it may do at the others, until it ends | 6 |
| T60 | **A report tells the inbox more than the person means**: a link that opens something, a code on a picture | the page goes along as a path only, and idp refuses one with more; the dialog shows what goes along and warns about pictures; no name and no address; the key goes to the address of the operator only | a secret that somebody writes into the text or leaves on a picture | 14 |

### Running it

| # | Threat | Answer | Remains | Phase |
|---|---|---|---|---|
| T27 | **idp is down** | services go on with their sessions and policies for the agreed time; a second instance can take its place ([instances](instances.md)); nothing needed for the repair depends on idp ([operations](operations.md)) | no new sign-ins meanwhile | 1, 2, 13 |
| T28 | Flood: password checks eat memory, polls eat connections | four checks at once, a short queue, then "try again"; limits per address before any hashing; a request that waits for a sign-in has at most 8 kB and is gone after 15 min; polls only for registered services | a large flood on the line itself | 1 |
| T29 | **Dump or backup stolen** | seeds, upstream secrets, private keys and password hashes are sealed with a key that is not in the database; tokens and the keys of agents are random, 256 bits, and stored as hashes, also at the programs; backups are encrypted to a key that no server has; the virtual machine as a whole is not backed up | names, addresses, who used what when | 1 |
| T30 | **Edge machine taken over** (E6) | own services talk to idp on the internal way, where idp ends TLS itself with a certificate of its own CA; no proxy can take its place there. For the public name that is up to who runs it: a CAA record binds its certificates to one account ([RFC 8657](sources.md)), whose key does not lie on that machine | a machine that holds a certificate for the name, or can get one, can show a fake idp under the right name | 1, 2 |
| T31 | Emergency access misused | only on the machine itself, prints a link for 15 min that works once and opens the own factors, not administration; always in the audit log and by mail to all admins | root | 1 |
| T32 | Agent follows planted text and changes rights, with its key or **in the browser where its owner is signed in** | keys of agents are limited, and expire unless their owner chose that they do not; person-only actions; rights cannot be granted by a key; a key has at most what its owner has, and never counts as "signed in lately". It can ask for more, in words that are shown as its own, 30 times an hour, and 20 wait at most; the answer is given in the browser, after a sign-in of the last 15 minutes. At idp it opens nothing else. Giving rights, resetting factors, adding keys and redirect addresses need a touch of the passkey for that one act | what the key allows; in the browser, everything else its owner can do | 1, 6 |
| T33 | Hiding traces | log in the same transaction, no update or delete, a copy leaves the machine every minute | root, for what comes after | 1 |
| T34 | Poisoned dependency | lock files, nightly check, few dependencies, no scripts of others on the sign-in page | a fresh hole | 1 |
| T35 | **Somebody else's build replaces idp** (E10) | no automatic rollout; the release is built and signed outside the CI, and only a signed digest is rolled out ([operations](operations.md#where-it-runs)) | hostile code in idp's dependencies (T34); a break-out of a CI that runs on idp's machine: it belongs on another one | 1 |
| T36 | **A restore revives** a suspended account, an ended session, a dropped key | all sessions end, all signing keys are new, the journal ends again what was ended; sign-in opens only after an admin has seen the list ([operations](operations.md#backup-and-restore)) | without a journal, or if its newest files are missing, the time since the backup | 1 |
| T51 | **Two that write at once**: the two instances do not see each other, and each takes the other for dead. One suspends Ada, the other lets her in | a change counts only when the other one has it; whoever does not have that needs the witness's line first, and the line exists once. Nobody opens at a start without having asked. Whoever is cut off closes after 10 s ([instances](instances.md)) | for up to 10 s, answers from an old state. Without a witness: a person who takes over while the other one still runs | 13 |
| T52 | **The witness is taken over**; it stands at the place that is easiest to reach | it has one line, no names, hashes or keys, and can give no command. An instance also has to miss the other one itself before it takes over, and does not believe what the other one contradicts: that works, or has gone on alone, or has a higher number | it can refuse, then nothing goes by itself. With a broken line between the two instances **and** a lying witness: T51 | 13 |
| T53 | **Everything lies twice**: hashes, seeds, sealing key on a second machine | it stands only where idp itself could stand, never on the edge machine; root there counts like root on idp's machine, and so does whatever else runs there | twice as many machines to look after | 13 |
| T54 | **A false copy** fetches the whole database, or reads along | the user for copying comes from one address and proves itself with a certificate that was exchanged by hand; TLS checks both sides; there is one copy, and *Health* names it | whoever has root on one of the two | 13 |
| T55 | **An old state comes back and writes**: the machine that was replaced, a snapshot of the hypervisor | the number of the writer only goes up; an instance asks before it opens, and closes when it sees a higher one, or when its copy has more than it has itself. Before that is compared, it neither opens nor tells the witness that it goes on alone; an old state is not merged, it is copied anew | a snapshot of the machine that writes, started while the copy is off: nobody is there who could know | 13 |

## Out of scope

- Root on idp's machine, or on the machine that hosts its virtual machine. It
  can read keys from memory. Answer: few people, few programs. Where it shares a
  machine, everything that can become root there counts here, the CI above all.
- Root on the machines that end TLS for idp's public name. They see every password and cookie that
  passes, and count as much as idp's machine.
- Malware on the person's own computer.
- An operator of the platform with bad intentions.

## Tests

Each threat of a phase that is built names a test that fails without the answer. `scripts/threats.test.mjs` checks that none
is left out and that the tests exist.

| # | Tests |
|---|---|
| T1 | `replaces the signing keys at once`, `keys_change_by_themselves` |
| T2 | `events_as_the_standard_writes_them`: an event is no token; that a program reads events only from the answer to its own question is tested in the kit |
| T3 | `serves programs, and nobody else, under the internal name`, `its_own_ca_and_no_other`; that a program takes no older bundle is tested in the kit |
| T4 | `answers about the tokens of a program to it alone, and drops them`, `is for its program, its address and its verifier alone` |
| T5 | `both_algorithms_sign_and_the_key_decides`, `which_keys_a_program_may_bring`, `events_as_the_standard_writes_them`, `nobody hears what is not meant for them` |
| T6 | `fifty_at_once`, `events_stay_until_they_are_taken`: numbers without a gap; that a program sees a missing one is tested in the kit |
| T7 | `addresses_are_compared_letter_by_letter`, `keeps a pushed request for the first browser, for one code (T7)`, `opens a session only for who has begun it, and leads nowhere else (FR-403, FR-407)` |
| T8 | `works once; a second time ends what came of the first (T8)`, `is for its program, its address and its verifier alone` |
| T9 | `an_address_belongs_to_whoever_reads_it`, `whoever_comes_back_is_alone`, `who_speaks_for_an_address`, `is not found by its address (US6.2)` |
| T10 | `eighty_at_once_are_ten`, `a_hundred_wrong_ones_from_one_network`, `only_what_is_hard_to_guess`, `takes as long whether there is an account or not`, `says early whether a code is right, and gives no more tries for it (FR-1002)` |
| T11 | `switches a password off after a hundred, but not for its owner`, `a_hundred_wrong_ones_in_a_row` |
| T12 | `makes the password not enough`, `answers only this site, this question and a person`, `tells who waits, to the browser that was sent only (FR-1001)` |
| T13 | `belongs to the browser that began it`, `refuses a page of another site`, `sets the protective headers`, `makes a key, connects an app and answers an agent, in every look` |
| T14 | `sets cookies scripts cannot read and knows the account`, `an_open_window_keeps_nobody_signed_in`, `is asked again for what matters, also by programs`, `writes when a browser signs in that the account has not seen (FR-037)` |
| T15 | `what_guards_the_account_has_no_choice`, `what_every_address_hears_always_comes`, `several_changes_go_out_in_one_mail`, `what_waits_is_said_in_full`, `stands for the password: a protected account asks for more (US6.3)`, `does not open the administration (US6.4)` |
| T16 | `writes to one address, and to all of them when the way in changes`, `protected: the link needs a recovery code, and never a password (T16)`, `administrative: no mail opens it; the command line does` |
| T17 | `nobody hears what is not meant for them` |
| T18 | `typed_in_a_program`, `what_a_program_says_of_its_accounts`, `T18: a program gets nobody in who has more to lose, and no other program takes passwords`; that a program cannot print the password is tested in the kit |
| T19 | `typing_pauses`, `a_program_that_lies_locks_nobody_out` |
| T20 | `what_idp_says_about_the_hosts`, `each_host_has_a_name_of_its_own`, `a_restore_ends_again_what_was_ended`: also open lines, `an_outpost_joins_and_hears_of_its_hosts`, `joins once, and proves itself for its own hosts only (FR-408)`, `goes on after a restart, and closes when it is over (US2)`, `opens a session only for who has begun it, and leads nowhere else (FR-403, FR-407)` |
| T21 | `an_outpost_that_is_cut_off_closes`, `an_older_idp_is_not_heard`, `a_host_that_was_refused_comes_back`; in the kit: what goes after a minute, 15 minutes and a day without idp |
| T22 | `an_app_hears_who_is_there`, `nobody_says_themselves_who_they_are`, `signs people in behind %s (US1)`; that the proxy takes away what a client sent is its [configuration](outposts.md#the-reverse-proxy): by hand, with a real nginx, Caddy and Traefik |
| T23 | `without a witness a person decides (US3)`: the new writer begins a new epoch, which every answer names; `what_idp_says_about_the_hosts`, `an_older_idp_is_not_heard`; that a program takes nothing from an older one is tested in the kit |
| T24 | `no_method_reaches_into_another_tenant`, `every_table_belongs_to_a_tenant`, `without_a_tenant_a_query_fails` |
| T25 | `moving_in`, `who_may_bring_accounts`, `T25: who has no account opens one with a code to the address and the password from the program` |
| T26 | `what_an_admin_may_enter`, `keeps a photo for its owner (FR-1003)`, `refuses a request that is too large` |
| T27 | by hand, not done yet: the [hour without idp](deployment.md#drills) |
| T28 | `nobody_waits_for_ever`, `does not get in the way of eighty people at once`, `asking_has_limits` |
| T29 | `no_sealed_column_is_forgotten`, `no_password_hash_lies_open`, `no_seed_lies_open` |
| T30 | `its_own_ca_and_no_other`, `serves programs, and nobody else, under the internal name` |
| T31 | `lets an administrator in who lost everything, as far as a new passkey`, `makes no such link for others` |
| T32 | `an_act_is_confirmed_for_itself`, `is given for one touch each (US2.8)`, `a key works at once, where and as long as its owner wants`, `an agent asks for more, and its owner says yes`, `keys_in_a_bundle`, `many_wishes_at_once` |
| T33 | `the_log_is_insert_only`, `without_its_note_nothing_happens`, `a_changed_entry_breaks_the_seal` |
| T34 | no test: the nightly check of all dependencies ([updates](updates.md)) |
| T35 | `only a signed image is rolled out` |
| T36 | `a_restore_ends_again_what_was_ended` (keys of agents, too), `a_journal_with_nothing_new_is_not_a_missing_one`, `every_action_has_a_meaning` |
| T37 | in the kit: an event that cannot be used is passed over |
| T38 | `an account of a program belongs to one here once its owner says yes`: back again only right after signing in |
| T39 | `a program can ask for a proof itself (T39)`; that only the same account comes back is tested in the kit |
| T40 | `who_gains`, `who_gains_by_a_manifest`, `who_gains_by_a_rule`, `are taken back only with a touch: that opens something (T40)`, `changes_by_chance`, `is confirmed when somebody gets more to manage, whichever way (US6.1 to US6.3)`, `waits when somebody would get more by it (US4)` |
| T41 | `rules_by_chance`, `what_a_rule_becomes`, `what_cannot_be`; that a program refuses a bundle with something unknown is tested in the kit |
| T42 | `count a network only where an administrator has said so (US8.3, T42)`, `why_not`; that a key proves nothing is in the cases of the kit |
| T43 | `is for administrators`; what the person reads at the program is tested in the kit |
| T44 | `are given to a group, and the program hears of it (US1.1, US1.7)`; that a program goes by one source only is tested in the kit |
| T45 | `works once, and only where it shall (US2)`, `a_key_works_once_and_for_a_while`, `for_which_host` |
| T46 | `the_line_and_what_is_behind_it`, `a_false_idp_tells_an_outpost_nothing`; that a program compares it first is tested in the kit |
| T47 | `another_word_is_another_code`, `a_program_asks_to_be_connected`, `connects a program that somebody has the code of (US5)` |
| T48 | `what_a_program_may_say`, `a_program_connects_itself`, `never_goes_inside`, `whose_addresses`, `only_some_at_once`, `a_question_of_an_app` |
| T49 | `gives a program a new key, and nothing it had before counts (US4)`, `asking_has_limits`, `no_table_is_forgotten` |
| T50 | in the kit |
| T51 | `a_hundred_thousand_courses`, `the writer loses the other one and the witness (US4)`, `the machine of the writer stands still and goes on` |
| T52 | `hears_only_the_two_it_knows`, `remembers_its_line_and_admits_what_it_does_not_know`, `a_witness_that_lies_makes_nobody_the_writer`, `a_witness_that_lies_loses_nothing` |
| T53 | no test: which machine it is |
| T54 | `nobody else is the other one, and no key is missing`, `hears_only_the_two_it_knows` |
| T55 | `the machine of the writer is gone (US5)`, `nobody opens at a start without having asked`, `an old snapshot of the writer is started`, `an_old_state_of_the_writer_stays_closed` |
| T56 | `an app connects itself, and its person decides`, `an app that lies or asks for what is not there gets no yes`, `makes a key, connects an app and answers an agent, in every look`, `what_apps_call_themselves`, `names_without_tricks` |
| T57 | `a_connection`, `an app connects itself, and its person decides`, `two_with_one_connection` |
| T58 | `a new password by mail ends all keys, a changed one does not`, `a key works at once, where and as long as its owner wants`, `a_key` |
| T59 | `a_connection_has_one_program`, `a_question_of_an_app`, `an app connects itself, and its person decides`, `keys_in_a_bundle`; that a program takes a key only for what the bundle says is tested in the kit |
| T60 | `what_may_be_reported`, `passes on what somebody reports, and tells the inbox no name (014, US1)`, `refuses what does not belong into a report, and too many (014, US1)` |
| T61 | in the kit: a proof counts once, for a minute, at one program |
| T62 | `a_proof_for_a_program_is_no_assertion`; that no program takes an assertion, and that nothing the other side says changes the audience, is tested in the kit |
| T63 | `who_gains`, `what_cannot_be`, `gets a role by name, and the other one learns its key (US1, US2.5)`, `goes on with a new key, and ends with the role (US3)` |
| T64 | `gives a role to a program, and says what that opens (specs/016)` |
| T65 | `goes on with a new key, and ends with the role (US3)`, `gives a role to a program, and says what that opens (specs/016)`; that a copy signs nothing is tested in the kit |
| T66 | `what_a_program_says_is_cut_to_what_we_show`, `what a program must not do (T66, T68)` |
| T67 | `a program answers for itself, and idp keeps nothing (T67)`, `a program knows the address that somebody chose for it (T67)`, `a program shows news on devices as well (specs/019, T67)` |
| T68 | `a_channel_ends_with_the_program`, `a_program_has_so_many_and_no_more`, `what a program must not do (T66, T68)` |
| T69 | `who_is_gone_stays_open_until_the_program_has_cleared_up`: an id that nobody knows is *unknown*; that only *gone* clears anything up is tested in the kit |
| T70 | `who_is_gone_stays_open_until_the_program_has_cleared_up` |
