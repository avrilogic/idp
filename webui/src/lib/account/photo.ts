/** Photos of people: small squares, made in the browser. */

const SIDE = 256;

/** An address that shows it. No other site and no other page can ask for it. */
export function address(photo: Uint8Array): string {
	if (!photo.length) return '';
	// The backend lets in only these three.
	const type = photo[0] === 0xff ? 'jpeg' : photo[0] === 0x89 ? 'png' : 'webp';
	let raw = '';
	for (let i = 0; i < photo.length; i += 8192) raw += String.fromCharCode(...photo.subarray(i, i + 8192));
	return `data:image/${type};base64,${btoa(raw)}`;
}

/**
 * The middle of a picture as a small JPEG. It is painted anew, so what a camera
 * writes into the file, such as the place, stays here.
 */
export async function square(file: Blob): Promise<Uint8Array<ArrayBuffer>> {
	const picture = await createImageBitmap(file).catch(() => {
		throw new Error('This file is no picture that your browser knows.');
	});
	const side = Math.min(picture.width, picture.height);
	const canvas = Object.assign(document.createElement('canvas'), { width: SIDE, height: SIDE });
	const pen = canvas.getContext('2d')!;
	pen.fillStyle = '#fff'; // under see-through parts
	pen.fillRect(0, 0, SIDE, SIDE);
	pen.imageSmoothingQuality = 'high';
	pen.drawImage(picture, (picture.width - side) / 2, (picture.height - side) / 2, side, side, 0, 0, SIDE, SIDE);
	picture.close();
	const small = await new Promise<Blob | null>((done) => canvas.toBlob(done, 'image/jpeg', 0.88));
	if (!small) throw new Error('The picture could not be made smaller.');
	return new Uint8Array(await small.arrayBuffer());
}
