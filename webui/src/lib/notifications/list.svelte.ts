import { toast } from 'svelte-sonner';
import { agent, errorText, notification } from '../api.js';
import type { Notification } from '../gen/idp/v1/notification_pb.js';

/** The number at the bell. */
class Bell {
	count = $state(0);
	private asking = false;

	/** Asks for it. That nobody answers is no news for somebody who reads a page. */
	async look() {
		if (this.asking || document.hidden) return;
		this.asking = true;
		try {
			this.count = Number((await notification.lookAtBell({})).count);
		} catch {
			// The next call says it, or the next minute is better.
		} finally {
			this.asking = false;
		}
	}
}
export const bell = new Bell();

interface Filter {
	onlyNew?: boolean;
	administration?: boolean;
}

/** What stands at the bell, and on the page with everything. */
export class List {
	waiting = $state.raw<Notification[]>([]);
	entries = $state.raw<Notification[]>([]);
	more = $state(false);
	busy = $state(false);
	/** Whether there was an answer yet. */
	there = $state(false);
	private filter: Filter = {};

	private async act(what: () => Promise<unknown>) {
		this.busy = true;
		try {
			await what();
		} catch (err) {
			toast.error(errorText(err));
		} finally {
			this.busy = false;
		}
	}

	load = (filter: Filter = {}) =>
		this.act(async () => {
			this.filter = filter;
			const found = await notification.listNotifications(filter);
			// Meanwhile somebody chose another part.
			if (this.filter !== filter) return;
			({ waiting: this.waiting, entries: this.entries, more: this.more } = found);
			bell.count = Number(found.count);
			this.there = true;
		});

	older = () =>
		this.act(async () => {
			const found = await notification.listNotifications({ ...this.filter, before: this.entries.at(-1)?.id });
			this.entries = [...this.entries, ...found.entries];
			this.more = found.more;
		});

	private seen(which: (e: Notification) => boolean) {
		this.entries = this.entries.map((e) => (which(e) ? { ...e, read: true } : e));
	}

	read = (which: Notification[]) =>
		this.act(async () => {
			const ids = which.filter((e) => !e.read).map((e) => e.id);
			if (!ids.length) return;
			bell.count = Number((await notification.markRead({ ids })).count);
			this.seen((e) => ids.includes(e.id));
		});

	/** All that was there when the list was loaded. */
	readAll = () =>
		this.act(async () => {
			// The newest of all, not only of the part that is shown.
			const [newest] = (await notification.listNotifications({})).entries;
			if (!newest) return;
			bell.count = Number((await notification.markRead({ until: newest.id })).count);
			this.seen(() => true);
		});

	/** Says no to an agent. A yes needs a look at what it is for (Keys.svelte). */
	refuse = (wish: Notification) =>
		this.act(async () => {
			await agent.refuseWish({ id: wish.id });
			this.waiting = this.waiting.filter((w) => w.id !== wish.id);
			toast.success('It cannot ask for that again for 30 days');
			await bell.look();
		});
}
