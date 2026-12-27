import * as v from 'valibot';
import { text } from '../schema.js';

export const report = v.object({
	kind: v.picklist(['bug', 'idea', 'question']),
	title: text('The title', 200),
	text: text('The description', 10_000),
	/** Whether the page and the browser go along. */
	along: v.boolean()
});
