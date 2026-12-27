import LinesBoard from './lines/Board.svelte';
import LinesDoor from './lines/Door.svelte';
import LinesHead from './lines/Head.svelte';
import LinesMark from './lines/Mark.svelte';
import LinesMini from './lines/Mini.svelte';
import type { LookId } from './looks.js';
import PassBoard from './pass/Board.svelte';
import PassDoor from './pass/Door.svelte';
import PassHead from './pass/Head.svelte';
import PassMark from './pass/Mark.svelte';
import PassMini from './pass/Mini.svelte';
import RingBoard from './ring/Board.svelte';
import RingDoor from './ring/Door.svelte';
import RingHead from './ring/Head.svelte';
import RingMark from './ring/Mark.svelte';
import RingMini from './ring/Mini.svelte';
import type { Frame } from './way.js';
import WordsBoard from './words/Board.svelte';
import WordsDoor from './words/Door.svelte';
import WordsHead from './words/Head.svelte';
import WordsMark from './words/Mark.svelte';
import WordsMini from './words/Mini.svelte';

/** What only one look has. Everything else is the same in all of them. */
export const frames: Record<LookId, Frame> = {
	pass: { Mark: PassMark, Door: PassDoor, Head: PassHead, Board: PassBoard, Mini: PassMini },
	ring: { Mark: RingMark, Door: RingDoor, Head: RingHead, Board: RingBoard, Mini: RingMini },
	words: { Mark: WordsMark, Door: WordsDoor, Head: WordsHead, Board: WordsBoard, Mini: WordsMini },
	lines: { Mark: LinesMark, Door: LinesDoor, Head: LinesHead, Board: LinesBoard, Mini: LinesMini }
};
