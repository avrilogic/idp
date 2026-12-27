import type { MessageInitShape } from '@bufbuild/protobuf';
import type { Holder, HolderSchema } from '../gen/idp/v1/rights_pb.js';

// Who has a role, as one text for addresses and forms: `all`, `group:<id>`,
// `person:<id>`; empty: nobody is chosen.
export const ALL = 'all';
export const group = (id: string) => `group:${id}`;
export const person = (id: string) => `person:${id}`;

export function read(text: string): { kind: 'none' | 'all' | 'group' | 'person'; id: string } {
	const [, kind, id] = /^(group|person):([0-9a-f-]{36})$/.exec(text) ?? [];
	if (kind) return { kind: kind as 'group' | 'person', id: id! };
	return { kind: text === ALL ? 'all' : 'none', id: '' };
}

/** For a call; undefined if nobody is chosen. */
export function toHolder(text: string): MessageInitShape<typeof HolderSchema> | undefined {
	const { kind, id } = read(text);
	if (kind === 'none') return undefined;
	const who = { all: { case: 'everybody', value: true }, group: { case: 'groupId', value: id }, person: { case: 'accountId', value: id } } as const;
	return { who: who[kind] };
}

export function fromHolder(holder: Holder | undefined): string {
	switch (holder?.who.case) {
		case 'accountId':
			return person(holder.who.value);
		case 'groupId':
			return group(holder.who.value);
		case 'everybody':
			return ALL;
		default:
			return '';
	}
}
