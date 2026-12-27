import type { Component } from 'svelte';
import BookOpen from '@lucide/svelte/icons/book-open';
import Bot from '@lucide/svelte/icons/bot';
import Calendar from '@lucide/svelte/icons/calendar';
import CarFront from '@lucide/svelte/icons/car-front';
import ChartLine from '@lucide/svelte/icons/chart-line';
import Clock from '@lucide/svelte/icons/clock';
import Cloud from '@lucide/svelte/icons/cloud';
import Code from '@lucide/svelte/icons/code';
import Dices from '@lucide/svelte/icons/dices';
import FileText from '@lucide/svelte/icons/file-text';
import FlaskConical from '@lucide/svelte/icons/flask-conical';
import Folder from '@lucide/svelte/icons/folder';
import Globe from '@lucide/svelte/icons/globe';
import GraduationCap from '@lucide/svelte/icons/graduation-cap';
import Heart from '@lucide/svelte/icons/heart';
import House from '@lucide/svelte/icons/house';
import Image from '@lucide/svelte/icons/image';
import KeyRound from '@lucide/svelte/icons/key-round';
import Mail from '@lucide/svelte/icons/mail';
import Map from '@lucide/svelte/icons/map';
import MessageCircle from '@lucide/svelte/icons/message-circle';
import Music from '@lucide/svelte/icons/music';
import Newspaper from '@lucide/svelte/icons/newspaper';
import NotebookPen from '@lucide/svelte/icons/notebook-pen';
import Play from '@lucide/svelte/icons/play';
import Printer from '@lucide/svelte/icons/printer';
import Server from '@lucide/svelte/icons/server';
import ShoppingCart from '@lucide/svelte/icons/shopping-cart';
import Terminal from '@lucide/svelte/icons/terminal';
import Users from '@lucide/svelte/icons/users';
import Wallet from '@lucide/svelte/icons/wallet';
import Wrench from '@lucide/svelte/icons/wrench';

/** The icons a program can have, by the name the backend keeps. Never rename one. */
export const icons: Record<string, Component> = {
	'book-open': BookOpen,
	bot: Bot,
	calendar: Calendar,
	'car-front': CarFront,
	'chart-line': ChartLine,
	clock: Clock,
	cloud: Cloud,
	code: Code,
	dices: Dices,
	'file-text': FileText,
	'flask-conical': FlaskConical,
	folder: Folder,
	globe: Globe,
	'graduation-cap': GraduationCap,
	heart: Heart,
	house: House,
	image: Image,
	'key-round': KeyRound,
	mail: Mail,
	map: Map,
	'message-circle': MessageCircle,
	music: Music,
	newspaper: Newspaper,
	'notebook-pen': NotebookPen,
	play: Play,
	printer: Printer,
	server: Server,
	'shopping-cart': ShoppingCart,
	terminal: Terminal,
	users: Users,
	wallet: Wallet,
	wrench: Wrench
};

/** One of the five series of the theme, always the same for a program. */
export function signOf(id: string): number {
	let sum = 0;
	for (const c of id) sum = (sum * 31 + c.codePointAt(0)!) % 9973;
	return (sum % 5) + 1;
}
