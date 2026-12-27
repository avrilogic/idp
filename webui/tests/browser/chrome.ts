// A small driver for the Chrome that is installed here, over its DevTools
// protocol: enough for the few pages that only a real browser can check.
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const PLACES = [
	process.env.CHROME,
	'C:/Program Files/Google/Chrome/Application/chrome.exe',
	'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
	'/usr/bin/google-chrome',
	'/usr/bin/chromium'
];

type Answer = Record<string, any>; // the protocol has hundreds of them

/** In the page: what a person sees with this text or label. */
const FIND = `(text, field) => {
	const seen = (e) => e.checkVisibility() && e.getBoundingClientRect().width > 0;
	const all = field
		? [...document.querySelectorAll('label')].filter((l) => l.textContent.trim() === text).map((l) => l.control)
		: [...document.querySelectorAll('button, a, [role=menuitem]')].filter((e) => (e.ariaLabel ?? e.textContent).trim() === text);
	const e = all.filter((e) => e && seen(e) && !e.disabled).at(-1);
	if (!e) return null;
	e.scrollIntoView({ block: 'center' });
	const r = e.getBoundingClientRect();
	const [x, y] = [r.x + r.width / 2, r.y + r.height / 2];
	// A dialog that is just going still lies over it.
	return e.contains(document.elementFromPoint(x, y)) ? { x, y } : null;
}`;

export class Chrome {
	/** What the page complained about, e.g. that the content policy stopped something. */
	complaints: string[] = [];
	private last = 0;
	private waiting = new Map<number, (answer: Answer) => void>();
	private session = '';
	private device = '';

	private constructor(
		private socket: WebSocket,
		private stop: () => void
	) {
		socket.onmessage = ({ data }) => {
			const m = JSON.parse(data) as Answer;
			if (m.id) return this.waiting.get(m.id)?.(m);
			if (m.method === 'Runtime.exceptionThrown') this.complaints.push(JSON.stringify(m.params.exceptionDetails));
			// That a call is refused (source: network) is part of the play.
			const { level, source, text } = m.params?.entry ?? {};
			if (level === 'error' && source !== 'network') this.complaints.push(text);
		};
	}

	static async start(): Promise<Chrome> {
		const bin = PLACES.find((p) => p && existsSync(p));
		if (!bin) throw new Error('no Chrome found; name it in CHROME');
		const dir = mkdtempSync(join(tmpdir(), 'idp-chrome-'));
		const args = ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${dir}`, '--no-first-run', '--window-size=1100,1000'];
		const chrome = spawn(bin, [...args, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
		const address = await new Promise<string>((done, fail) => {
			let said = '';
			chrome.stderr.on('data', (d) => {
				said += d;
				const at = said.match(/DevTools listening on (\S+)/)?.[1];
				if (at) done(at);
			});
			chrome.on('exit', () => fail(new Error(`Chrome ended: ${said}`)));
		});
		const socket = new WebSocket(address);
		await new Promise((done) => (socket.onopen = done));
		const c = new Chrome(socket, () => {
			chrome.on('exit', () => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));
		});
		const { targetId } = await c.send('Target.createTarget', { url: 'about:blank' });
		c.session = (await c.send('Target.attachToTarget', { targetId, flatten: true })).sessionId;
		for (const part of ['Page', 'Runtime', 'Log', 'WebAuthn']) await c.send(`${part}.enable`);
		return c;
	}

	async close() {
		this.stop();
		this.session = '';
		await this.send('Browser.close');
	}

	async send(method: string, params: object = {}): Promise<Answer> {
		const id = ++this.last;
		const answer = new Promise<Answer>((done) => this.waiting.set(id, done));
		this.socket.send(JSON.stringify({ id, method, params, sessionId: this.session || undefined }));
		const { result, error } = await answer;
		if (error) throw new Error(`${method}: ${error.message}`);
		return result;
	}

	/** Gives the browser another device, without passkeys, that says yes to everything. */
	async newDevice() {
		if (this.device) await this.send('WebAuthn.removeVirtualAuthenticator', { authenticatorId: this.device });
		const options = {
			protocol: 'ctap2',
			transport: 'internal',
			hasResidentKey: true,
			hasUserVerification: true,
			isUserVerified: true,
			automaticPresenceSimulation: true
		};
		this.device = (await this.send('WebAuthn.addVirtualAuthenticator', { options })).authenticatorId;
	}

	/** Does something in the window that the page opened, until it is gone. */
	async inWindow(what: () => Promise<unknown>) {
		const page = this.session;
		const targets = async () => {
			this.session = '';
			const { targetInfos } = await this.send('Target.getTargets');
			this.session = page;
			return targetInfos as { targetId: string; type: string; openerId?: string }[];
		};
		const opened = async () => (await targets()).find((t) => t.type === 'page' && t.openerId) ?? null;
		const { targetId } = await this.until('the other window', opened);
		this.session = (await this.send('Target.attachToTarget', { targetId, flatten: true })).sessionId;
		await what();
		await this.until('the other window to close', async () => !(await targets()).some((t) => t.targetId === targetId));
		this.session = page;
	}

	async run<T>(code: string): Promise<T> {
		const { result, exceptionDetails } = await this.send('Runtime.evaluate', { expression: code, awaitPromise: true, returnByValue: true });
		if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
		return result.value;
	}

	async until<T>(what: string, look: () => Promise<T | null | false>): Promise<T> {
		for (let i = 0; i < 100; i++) {
			const found = await look().catch(() => null); // the page may just be loading
			if (found) return found;
			await new Promise((done) => setTimeout(done, 50));
		}
		throw new Error(`waited 5 s for ${what}; the page says: ${await this.text()}`);
	}

	text = () => this.run<string>('document.body.innerText');
	open = (url: string) => this.send('Page.navigate', { url });
	sees = (text: string) => this.until(`"${text}"`, async () => (await this.text()).includes(text));
	at = (path: string) => this.until(`the page ${path}`, () => this.run<boolean>(`location.pathname === ${JSON.stringify(path)}`));

	/** Clicks what has this text, as a mouse does: at its place. */
	async click(text: string, field = false) {
		let last = '';
		const spot = await this.until(`${field ? 'the field' : 'the button'} "${text}"`, async () => {
			const spot = await this.run<{ x: number; y: number } | null>(`(${FIND})(${JSON.stringify(text)}, ${field})`);
			// Dialogs come in moving.
			const still = JSON.stringify(spot) === last;
			last = JSON.stringify(spot);
			return still && spot;
		});
		for (const type of ['mousePressed', 'mouseReleased']) {
			await this.send('Input.dispatchMouseEvent', { type, ...spot, button: 'left', clickCount: 1 });
		}
	}

	/** Picks one of an open select. */
	async choose(option: string) {
		await this.until(`the option "${option}"`, () =>
			this.run<boolean>(`{
				const one = [...document.querySelectorAll('[role=option]')].find((e) => e.textContent.trim() === ${JSON.stringify(option)});
				one?.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerType: 'mouse' }));
				!!one;
			}`)
		);
	}

	async fill(label: string, value: string) {
		await this.click(label, true);
		await this.run('document.activeElement.select?.()');
		await this.send('Input.insertText', { text: value });
	}

	/** Keeps a picture if IDP_PICTURES names a folder for them. */
	async picture(name: string) {
		const dir = process.env.IDP_PICTURES;
		if (!dir) return;
		await new Promise((done) => setTimeout(done, 300));
		mkdirSync(dir, { recursive: true });
		const { data } = await this.send('Page.captureScreenshot');
		writeFileSync(join(dir, `${name}.png`), Buffer.from(data, 'base64'));
	}
}
