import { setTheme, theme } from 'mode-watcher';
import { defaultTheme } from '../themes.js';
import { KEPT, known, themeAfter, type LookId } from './looks.js';

/** The look this browser has chosen; app.html sets it before the first paint. */
class Look {
	id = $state<LookId>(known(globalThis.document?.documentElement.dataset.look));

	choose(id: LookId) {
		setTheme(themeAfter(this.id, id, theme.current || defaultTheme));
		this.id = id;
		document.documentElement.dataset.look = id;
		try {
			localStorage.setItem(KEPT, id);
		} catch {
			// Storage is blocked: until the page is closed.
		}
	}
}

export const look = new Look();
