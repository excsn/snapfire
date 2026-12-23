import { parse, VERSION } from 'svelte/compiler';
import dedent from 'dedent-js';
import path__default, { join, resolve, dirname, basename } from 'path';
import { pascalCase } from 'scule';

// src/vlq.ts
var comma = ",".charCodeAt(0);
var semicolon = ";".charCodeAt(0);
var chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
var intToChar = new Uint8Array(64);
var charToInt = new Uint8Array(128);
for (let i = 0; i < chars.length; i++) {
  const c = chars.charCodeAt(i);
  intToChar[i] = c;
  charToInt[c] = i;
}
function encodeInteger(builder, num) {
  do {
    let clamped = num & 31;
    num >>>= 5;
    if (num > 0) clamped |= 32;
    builder.write(intToChar[clamped]);
  } while (num > 0);
}
function encodeSign(num) {
  return num < 0 ? -num << 1 | 1 : num << 1;
}

// src/strings.ts
var bufLength = 1024 * 16;
var td = typeof TextDecoder !== "undefined" ? /* @__PURE__ */ new TextDecoder() : typeof Buffer !== "undefined" ? {
  decode(buf) {
    const out = Buffer.from(buf.buffer, buf.byteOffset, buf.byteLength);
    return out.toString();
  }
} : {
  decode(buf) {
    let out = "";
    for (let i = 0; i < buf.length; i++) {
      out += String.fromCharCode(buf[i]);
    }
    return out;
  }
};
var StringWriter = class {
  constructor() {
    this.pos = 0;
    this.out = "";
    this.buffer = new Uint8Array(bufLength);
  }
  write(v) {
    const { buffer } = this;
    buffer[this.pos++] = v;
    if (this.pos === bufLength) {
      this.out += td.decode(buffer);
      this.pos = 0;
    }
  }
  flush() {
    const { buffer, out, pos } = this;
    return pos > 0 ? out + td.decode(buffer.subarray(0, pos)) : out;
  }
};
function encode(decoded) {
  const writer = new StringWriter();
  let sourcesIndex = 0;
  let sourceLine = 0;
  let sourceColumn = 0;
  let namesIndex = 0;
  for (let i = 0; i < decoded.length; i++) {
    const line = decoded[i];
    if (i > 0) writer.write(semicolon);
    if (line.length === 0) continue;
    let genColumn = 0;
    for (let j = 0; j < line.length; j++) {
      const segment = line[j];
      if (j > 0) writer.write(comma);
      encodeInteger(writer, encodeSign(segment[0] - genColumn));
      genColumn = segment[0];
      if (segment.length === 1) continue;
      encodeInteger(writer, encodeSign(segment[1] - sourcesIndex));
      encodeInteger(writer, encodeSign(segment[2] - sourceLine));
      encodeInteger(writer, encodeSign(segment[3] - sourceColumn));
      sourcesIndex = segment[1];
      sourceLine = segment[2];
      sourceColumn = segment[3];
      if (segment.length === 4) continue;
      encodeInteger(writer, encodeSign(segment[4] - namesIndex));
      namesIndex = segment[4];
    }
  }
  return writer.flush();
}

class BitSet {
	constructor(arg) {
		this.bits = arg instanceof BitSet ? arg.bits.slice() : [];
	}

	add(n) {
		this.bits[n >> 5] |= 1 << (n & 31);
	}

	has(n) {
		return !!(this.bits[n >> 5] & (1 << (n & 31)));
	}
}

class Chunk {
	constructor(start, end, content) {
		this.start = start;
		this.end = end;
		this.original = content;

		this.intro = '';
		this.outro = '';

		this.content = content;
		this.storeName = false;
		this.edited = false;

		{
			this.previous = null;
			this.next = null;
		}
	}

	appendLeft(content) {
		this.outro += content;
	}

	appendRight(content) {
		this.intro = this.intro + content;
	}

	clone() {
		const chunk = new Chunk(this.start, this.end, this.original);

		chunk.intro = this.intro;
		chunk.outro = this.outro;
		chunk.content = this.content;
		chunk.storeName = this.storeName;
		chunk.edited = this.edited;

		return chunk;
	}

	contains(index) {
		return this.start < index && index < this.end;
	}

	eachNext(fn) {
		let chunk = this;
		while (chunk) {
			fn(chunk);
			chunk = chunk.next;
		}
	}

	eachPrevious(fn) {
		let chunk = this;
		while (chunk) {
			fn(chunk);
			chunk = chunk.previous;
		}
	}

	edit(content, storeName, contentOnly) {
		this.content = content;
		if (!contentOnly) {
			this.intro = '';
			this.outro = '';
		}
		this.storeName = storeName;

		this.edited = true;

		return this;
	}

	prependLeft(content) {
		this.outro = content + this.outro;
	}

	prependRight(content) {
		this.intro = content + this.intro;
	}

	reset() {
		this.intro = '';
		this.outro = '';
		if (this.edited) {
			this.content = this.original;
			this.storeName = false;
			this.edited = false;
		}
	}

	split(index) {
		const sliceIndex = index - this.start;

		const originalBefore = this.original.slice(0, sliceIndex);
		const originalAfter = this.original.slice(sliceIndex);

		this.original = originalBefore;

		const newChunk = new Chunk(index, this.end, originalAfter);
		newChunk.outro = this.outro;
		this.outro = '';

		this.end = index;

		if (this.edited) {
			// after split we should save the edit content record into the correct chunk
			// to make sure sourcemap correct
			// For example:
			// '  test'.trim()
			//     split   -> '  ' + 'test'
			//   ✔️ edit    -> '' + 'test'
			//   ✖️ edit    -> 'test' + '' 
			// TODO is this block necessary?...
			newChunk.edit('', false);
			this.content = '';
		} else {
			this.content = originalBefore;
		}

		newChunk.next = this.next;
		if (newChunk.next) newChunk.next.previous = newChunk;
		newChunk.previous = this;
		this.next = newChunk;

		return newChunk;
	}

	toString() {
		return this.intro + this.content + this.outro;
	}

	trimEnd(rx) {
		this.outro = this.outro.replace(rx, '');
		if (this.outro.length) return true;

		const trimmed = this.content.replace(rx, '');

		if (trimmed.length) {
			if (trimmed !== this.content) {
				this.split(this.start + trimmed.length).edit('', undefined, true);
				if (this.edited) {
					// save the change, if it has been edited
					this.edit(trimmed, this.storeName, true);
				}
			}
			return true;
		} else {
			this.edit('', undefined, true);

			this.intro = this.intro.replace(rx, '');
			if (this.intro.length) return true;
		}
	}

	trimStart(rx) {
		this.intro = this.intro.replace(rx, '');
		if (this.intro.length) return true;

		const trimmed = this.content.replace(rx, '');

		if (trimmed.length) {
			if (trimmed !== this.content) {
				const newChunk = this.split(this.end - trimmed.length);
				if (this.edited) {
					// save the change, if it has been edited
					newChunk.edit(trimmed, this.storeName, true);
				}
				this.edit('', undefined, true);
			}
			return true;
		} else {
			this.edit('', undefined, true);

			this.outro = this.outro.replace(rx, '');
			if (this.outro.length) return true;
		}
	}
}

function getBtoa() {
	if (typeof globalThis !== 'undefined' && typeof globalThis.btoa === 'function') {
		return (str) => globalThis.btoa(unescape(encodeURIComponent(str)));
	} else if (typeof Buffer === 'function') {
		return (str) => Buffer.from(str, 'utf-8').toString('base64');
	} else {
		return () => {
			throw new Error('Unsupported environment: `window.btoa` or `Buffer` should be supported.');
		};
	}
}

const btoa = /*#__PURE__*/ getBtoa();

class SourceMap {
	constructor(properties) {
		this.version = 3;
		this.file = properties.file;
		this.sources = properties.sources;
		this.sourcesContent = properties.sourcesContent;
		this.names = properties.names;
		this.mappings = encode(properties.mappings);
		if (typeof properties.x_google_ignoreList !== 'undefined') {
			this.x_google_ignoreList = properties.x_google_ignoreList;
		}
	}

	toString() {
		return JSON.stringify(this);
	}

	toUrl() {
		return 'data:application/json;charset=utf-8;base64,' + btoa(this.toString());
	}
}

function guessIndent(code) {
	const lines = code.split('\n');

	const tabbed = lines.filter((line) => /^\t+/.test(line));
	const spaced = lines.filter((line) => /^ {2,}/.test(line));

	if (tabbed.length === 0 && spaced.length === 0) {
		return null;
	}

	// More lines tabbed than spaced? Assume tabs, and
	// default to tabs in the case of a tie (or nothing
	// to go on)
	if (tabbed.length >= spaced.length) {
		return '\t';
	}

	// Otherwise, we need to guess the multiple
	const min = spaced.reduce((previous, current) => {
		const numSpaces = /^ +/.exec(current)[0].length;
		return Math.min(numSpaces, previous);
	}, Infinity);

	return new Array(min + 1).join(' ');
}

function getRelativePath(from, to) {
	const fromParts = from.split(/[/\\]/);
	const toParts = to.split(/[/\\]/);

	fromParts.pop(); // get dirname

	while (fromParts[0] === toParts[0]) {
		fromParts.shift();
		toParts.shift();
	}

	if (fromParts.length) {
		let i = fromParts.length;
		while (i--) fromParts[i] = '..';
	}

	return fromParts.concat(toParts).join('/');
}

const toString = Object.prototype.toString;

function isObject(thing) {
	return toString.call(thing) === '[object Object]';
}

function getLocator(source) {
	const originalLines = source.split('\n');
	const lineOffsets = [];

	for (let i = 0, pos = 0; i < originalLines.length; i++) {
		lineOffsets.push(pos);
		pos += originalLines[i].length + 1;
	}

	return function locate(index) {
		let i = 0;
		let j = lineOffsets.length;
		while (i < j) {
			const m = (i + j) >> 1;
			if (index < lineOffsets[m]) {
				j = m;
			} else {
				i = m + 1;
			}
		}
		const line = i - 1;
		const column = index - lineOffsets[line];
		return { line, column };
	};
}

const wordRegex = /\w/;

class Mappings {
	constructor(hires) {
		this.hires = hires;
		this.generatedCodeLine = 0;
		this.generatedCodeColumn = 0;
		this.raw = [];
		this.rawSegments = this.raw[this.generatedCodeLine] = [];
		this.pending = null;
	}

	addEdit(sourceIndex, content, loc, nameIndex) {
		if (content.length) {
			const contentLengthMinusOne = content.length - 1;
			let contentLineEnd = content.indexOf('\n', 0);
			let previousContentLineEnd = -1;
			// Loop through each line in the content and add a segment, but stop if the last line is empty,
			// else code afterwards would fill one line too many
			while (contentLineEnd >= 0 && contentLengthMinusOne > contentLineEnd) {
				const segment = [this.generatedCodeColumn, sourceIndex, loc.line, loc.column];
				if (nameIndex >= 0) {
					segment.push(nameIndex);
				}
				this.rawSegments.push(segment);

				this.generatedCodeLine += 1;
				this.raw[this.generatedCodeLine] = this.rawSegments = [];
				this.generatedCodeColumn = 0;

				previousContentLineEnd = contentLineEnd;
				contentLineEnd = content.indexOf('\n', contentLineEnd + 1);
			}

			const segment = [this.generatedCodeColumn, sourceIndex, loc.line, loc.column];
			if (nameIndex >= 0) {
				segment.push(nameIndex);
			}
			this.rawSegments.push(segment);

			this.advance(content.slice(previousContentLineEnd + 1));
		} else if (this.pending) {
			this.rawSegments.push(this.pending);
			this.advance(content);
		}

		this.pending = null;
	}

	addUneditedChunk(sourceIndex, chunk, original, loc, sourcemapLocations) {
		let originalCharIndex = chunk.start;
		let first = true;
		// when iterating each char, check if it's in a word boundary
		let charInHiresBoundary = false;

		while (originalCharIndex < chunk.end) {
			if (this.hires || first || sourcemapLocations.has(originalCharIndex)) {
				const segment = [this.generatedCodeColumn, sourceIndex, loc.line, loc.column];

				if (this.hires === 'boundary') {
					// in hires "boundary", group segments per word boundary than per char
					if (wordRegex.test(original[originalCharIndex])) {
						// for first char in the boundary found, start the boundary by pushing a segment
						if (!charInHiresBoundary) {
							this.rawSegments.push(segment);
							charInHiresBoundary = true;
						}
					} else {
						// for non-word char, end the boundary by pushing a segment
						this.rawSegments.push(segment);
						charInHiresBoundary = false;
					}
				} else {
					this.rawSegments.push(segment);
				}
			}

			if (original[originalCharIndex] === '\n') {
				loc.line += 1;
				loc.column = 0;
				this.generatedCodeLine += 1;
				this.raw[this.generatedCodeLine] = this.rawSegments = [];
				this.generatedCodeColumn = 0;
				first = true;
			} else {
				loc.column += 1;
				this.generatedCodeColumn += 1;
				first = false;
			}

			originalCharIndex += 1;
		}

		this.pending = null;
	}

	advance(str) {
		if (!str) return;

		const lines = str.split('\n');

		if (lines.length > 1) {
			for (let i = 0; i < lines.length - 1; i++) {
				this.generatedCodeLine++;
				this.raw[this.generatedCodeLine] = this.rawSegments = [];
			}
			this.generatedCodeColumn = 0;
		}

		this.generatedCodeColumn += lines[lines.length - 1].length;
	}
}

const n = '\n';

const warned = {
	insertLeft: false,
	insertRight: false,
	storeName: false,
};

class MagicString {
	constructor(string, options = {}) {
		const chunk = new Chunk(0, string.length, string);

		Object.defineProperties(this, {
			original: { writable: true, value: string },
			outro: { writable: true, value: '' },
			intro: { writable: true, value: '' },
			firstChunk: { writable: true, value: chunk },
			lastChunk: { writable: true, value: chunk },
			lastSearchedChunk: { writable: true, value: chunk },
			byStart: { writable: true, value: {} },
			byEnd: { writable: true, value: {} },
			filename: { writable: true, value: options.filename },
			indentExclusionRanges: { writable: true, value: options.indentExclusionRanges },
			sourcemapLocations: { writable: true, value: new BitSet() },
			storedNames: { writable: true, value: {} },
			indentStr: { writable: true, value: undefined },
			ignoreList: { writable: true, value: options.ignoreList },
		});

		this.byStart[0] = chunk;
		this.byEnd[string.length] = chunk;
	}

	addSourcemapLocation(char) {
		this.sourcemapLocations.add(char);
	}

	append(content) {
		if (typeof content !== 'string') throw new TypeError('outro content must be a string');

		this.outro += content;
		return this;
	}

	appendLeft(index, content) {
		if (typeof content !== 'string') throw new TypeError('inserted content must be a string');

		this._split(index);

		const chunk = this.byEnd[index];

		if (chunk) {
			chunk.appendLeft(content);
		} else {
			this.intro += content;
		}
		return this;
	}

	appendRight(index, content) {
		if (typeof content !== 'string') throw new TypeError('inserted content must be a string');

		this._split(index);

		const chunk = this.byStart[index];

		if (chunk) {
			chunk.appendRight(content);
		} else {
			this.outro += content;
		}
		return this;
	}

	clone() {
		const cloned = new MagicString(this.original, { filename: this.filename });

		let originalChunk = this.firstChunk;
		let clonedChunk = (cloned.firstChunk = cloned.lastSearchedChunk = originalChunk.clone());

		while (originalChunk) {
			cloned.byStart[clonedChunk.start] = clonedChunk;
			cloned.byEnd[clonedChunk.end] = clonedChunk;

			const nextOriginalChunk = originalChunk.next;
			const nextClonedChunk = nextOriginalChunk && nextOriginalChunk.clone();

			if (nextClonedChunk) {
				clonedChunk.next = nextClonedChunk;
				nextClonedChunk.previous = clonedChunk;

				clonedChunk = nextClonedChunk;
			}

			originalChunk = nextOriginalChunk;
		}

		cloned.lastChunk = clonedChunk;

		if (this.indentExclusionRanges) {
			cloned.indentExclusionRanges = this.indentExclusionRanges.slice();
		}

		cloned.sourcemapLocations = new BitSet(this.sourcemapLocations);

		cloned.intro = this.intro;
		cloned.outro = this.outro;

		return cloned;
	}

	generateDecodedMap(options) {
		options = options || {};

		const sourceIndex = 0;
		const names = Object.keys(this.storedNames);
		const mappings = new Mappings(options.hires);

		const locate = getLocator(this.original);

		if (this.intro) {
			mappings.advance(this.intro);
		}

		this.firstChunk.eachNext((chunk) => {
			const loc = locate(chunk.start);

			if (chunk.intro.length) mappings.advance(chunk.intro);

			if (chunk.edited) {
				mappings.addEdit(
					sourceIndex,
					chunk.content,
					loc,
					chunk.storeName ? names.indexOf(chunk.original) : -1,
				);
			} else {
				mappings.addUneditedChunk(sourceIndex, chunk, this.original, loc, this.sourcemapLocations);
			}

			if (chunk.outro.length) mappings.advance(chunk.outro);
		});

		return {
			file: options.file ? options.file.split(/[/\\]/).pop() : undefined,
			sources: [
				options.source ? getRelativePath(options.file || '', options.source) : options.file || '',
			],
			sourcesContent: options.includeContent ? [this.original] : undefined,
			names,
			mappings: mappings.raw,
			x_google_ignoreList: this.ignoreList ? [sourceIndex] : undefined,
		};
	}

	generateMap(options) {
		return new SourceMap(this.generateDecodedMap(options));
	}

	_ensureindentStr() {
		if (this.indentStr === undefined) {
			this.indentStr = guessIndent(this.original);
		}
	}

	_getRawIndentString() {
		this._ensureindentStr();
		return this.indentStr;
	}

	getIndentString() {
		this._ensureindentStr();
		return this.indentStr === null ? '\t' : this.indentStr;
	}

	indent(indentStr, options) {
		const pattern = /^[^\r\n]/gm;

		if (isObject(indentStr)) {
			options = indentStr;
			indentStr = undefined;
		}

		if (indentStr === undefined) {
			this._ensureindentStr();
			indentStr = this.indentStr || '\t';
		}

		if (indentStr === '') return this; // noop

		options = options || {};

		// Process exclusion ranges
		const isExcluded = {};

		if (options.exclude) {
			const exclusions =
				typeof options.exclude[0] === 'number' ? [options.exclude] : options.exclude;
			exclusions.forEach((exclusion) => {
				for (let i = exclusion[0]; i < exclusion[1]; i += 1) {
					isExcluded[i] = true;
				}
			});
		}

		let shouldIndentNextCharacter = options.indentStart !== false;
		const replacer = (match) => {
			if (shouldIndentNextCharacter) return `${indentStr}${match}`;
			shouldIndentNextCharacter = true;
			return match;
		};

		this.intro = this.intro.replace(pattern, replacer);

		let charIndex = 0;
		let chunk = this.firstChunk;

		while (chunk) {
			const end = chunk.end;

			if (chunk.edited) {
				if (!isExcluded[charIndex]) {
					chunk.content = chunk.content.replace(pattern, replacer);

					if (chunk.content.length) {
						shouldIndentNextCharacter = chunk.content[chunk.content.length - 1] === '\n';
					}
				}
			} else {
				charIndex = chunk.start;

				while (charIndex < end) {
					if (!isExcluded[charIndex]) {
						const char = this.original[charIndex];

						if (char === '\n') {
							shouldIndentNextCharacter = true;
						} else if (char !== '\r' && shouldIndentNextCharacter) {
							shouldIndentNextCharacter = false;

							if (charIndex === chunk.start) {
								chunk.prependRight(indentStr);
							} else {
								this._splitChunk(chunk, charIndex);
								chunk = chunk.next;
								chunk.prependRight(indentStr);
							}
						}
					}

					charIndex += 1;
				}
			}

			charIndex = chunk.end;
			chunk = chunk.next;
		}

		this.outro = this.outro.replace(pattern, replacer);

		return this;
	}

	insert() {
		throw new Error(
			'magicString.insert(...) is deprecated. Use prependRight(...) or appendLeft(...)',
		);
	}

	insertLeft(index, content) {
		if (!warned.insertLeft) {
			console.warn(
				'magicString.insertLeft(...) is deprecated. Use magicString.appendLeft(...) instead',
			); // eslint-disable-line no-console
			warned.insertLeft = true;
		}

		return this.appendLeft(index, content);
	}

	insertRight(index, content) {
		if (!warned.insertRight) {
			console.warn(
				'magicString.insertRight(...) is deprecated. Use magicString.prependRight(...) instead',
			); // eslint-disable-line no-console
			warned.insertRight = true;
		}

		return this.prependRight(index, content);
	}

	move(start, end, index) {
		if (index >= start && index <= end) throw new Error('Cannot move a selection inside itself');

		this._split(start);
		this._split(end);
		this._split(index);

		const first = this.byStart[start];
		const last = this.byEnd[end];

		const oldLeft = first.previous;
		const oldRight = last.next;

		const newRight = this.byStart[index];
		if (!newRight && last === this.lastChunk) return this;
		const newLeft = newRight ? newRight.previous : this.lastChunk;

		if (oldLeft) oldLeft.next = oldRight;
		if (oldRight) oldRight.previous = oldLeft;

		if (newLeft) newLeft.next = first;
		if (newRight) newRight.previous = last;

		if (!first.previous) this.firstChunk = last.next;
		if (!last.next) {
			this.lastChunk = first.previous;
			this.lastChunk.next = null;
		}

		first.previous = newLeft;
		last.next = newRight || null;

		if (!newLeft) this.firstChunk = first;
		if (!newRight) this.lastChunk = last;
		return this;
	}

	overwrite(start, end, content, options) {
		options = options || {};
		return this.update(start, end, content, { ...options, overwrite: !options.contentOnly });
	}

	update(start, end, content, options) {
		if (typeof content !== 'string') throw new TypeError('replacement content must be a string');

		if (this.original.length !== 0) {
			while (start < 0) start += this.original.length;
			while (end < 0) end += this.original.length;
		}

		if (end > this.original.length) throw new Error('end is out of bounds');
		if (start === end)
			throw new Error(
				'Cannot overwrite a zero-length range – use appendLeft or prependRight instead',
			);

		this._split(start);
		this._split(end);

		if (options === true) {
			if (!warned.storeName) {
				console.warn(
					'The final argument to magicString.overwrite(...) should be an options object. See https://github.com/rich-harris/magic-string',
				); // eslint-disable-line no-console
				warned.storeName = true;
			}

			options = { storeName: true };
		}
		const storeName = options !== undefined ? options.storeName : false;
		const overwrite = options !== undefined ? options.overwrite : false;

		if (storeName) {
			const original = this.original.slice(start, end);
			Object.defineProperty(this.storedNames, original, {
				writable: true,
				value: true,
				enumerable: true,
			});
		}

		const first = this.byStart[start];
		const last = this.byEnd[end];

		if (first) {
			let chunk = first;
			while (chunk !== last) {
				if (chunk.next !== this.byStart[chunk.end]) {
					throw new Error('Cannot overwrite across a split point');
				}
				chunk = chunk.next;
				chunk.edit('', false);
			}

			first.edit(content, storeName, !overwrite);
		} else {
			// must be inserting at the end
			const newChunk = new Chunk(start, end, '').edit(content, storeName);

			// TODO last chunk in the array may not be the last chunk, if it's moved...
			last.next = newChunk;
			newChunk.previous = last;
		}
		return this;
	}

	prepend(content) {
		if (typeof content !== 'string') throw new TypeError('outro content must be a string');

		this.intro = content + this.intro;
		return this;
	}

	prependLeft(index, content) {
		if (typeof content !== 'string') throw new TypeError('inserted content must be a string');

		this._split(index);

		const chunk = this.byEnd[index];

		if (chunk) {
			chunk.prependLeft(content);
		} else {
			this.intro = content + this.intro;
		}
		return this;
	}

	prependRight(index, content) {
		if (typeof content !== 'string') throw new TypeError('inserted content must be a string');

		this._split(index);

		const chunk = this.byStart[index];

		if (chunk) {
			chunk.prependRight(content);
		} else {
			this.outro = content + this.outro;
		}
		return this;
	}

	remove(start, end) {
		if (this.original.length !== 0) {
			while (start < 0) start += this.original.length;
			while (end < 0) end += this.original.length;
		}

		if (start === end) return this;

		if (start < 0 || end > this.original.length) throw new Error('Character is out of bounds');
		if (start > end) throw new Error('end must be greater than start');

		this._split(start);
		this._split(end);

		let chunk = this.byStart[start];

		while (chunk) {
			chunk.intro = '';
			chunk.outro = '';
			chunk.edit('');

			chunk = end > chunk.end ? this.byStart[chunk.end] : null;
		}
		return this;
	}

	reset(start, end) {
		if (this.original.length !== 0) {
			while (start < 0) start += this.original.length;
			while (end < 0) end += this.original.length;
		}

		if (start === end) return this;

		if (start < 0 || end > this.original.length) throw new Error('Character is out of bounds');
		if (start > end) throw new Error('end must be greater than start');

		this._split(start);
		this._split(end);

		let chunk = this.byStart[start];

		while (chunk) {
			chunk.reset();

			chunk = end > chunk.end ? this.byStart[chunk.end] : null;
		}
		return this;
	}

	lastChar() {
		if (this.outro.length) return this.outro[this.outro.length - 1];
		let chunk = this.lastChunk;
		do {
			if (chunk.outro.length) return chunk.outro[chunk.outro.length - 1];
			if (chunk.content.length) return chunk.content[chunk.content.length - 1];
			if (chunk.intro.length) return chunk.intro[chunk.intro.length - 1];
		} while ((chunk = chunk.previous));
		if (this.intro.length) return this.intro[this.intro.length - 1];
		return '';
	}

	lastLine() {
		let lineIndex = this.outro.lastIndexOf(n);
		if (lineIndex !== -1) return this.outro.substr(lineIndex + 1);
		let lineStr = this.outro;
		let chunk = this.lastChunk;
		do {
			if (chunk.outro.length > 0) {
				lineIndex = chunk.outro.lastIndexOf(n);
				if (lineIndex !== -1) return chunk.outro.substr(lineIndex + 1) + lineStr;
				lineStr = chunk.outro + lineStr;
			}

			if (chunk.content.length > 0) {
				lineIndex = chunk.content.lastIndexOf(n);
				if (lineIndex !== -1) return chunk.content.substr(lineIndex + 1) + lineStr;
				lineStr = chunk.content + lineStr;
			}

			if (chunk.intro.length > 0) {
				lineIndex = chunk.intro.lastIndexOf(n);
				if (lineIndex !== -1) return chunk.intro.substr(lineIndex + 1) + lineStr;
				lineStr = chunk.intro + lineStr;
			}
		} while ((chunk = chunk.previous));
		lineIndex = this.intro.lastIndexOf(n);
		if (lineIndex !== -1) return this.intro.substr(lineIndex + 1) + lineStr;
		return this.intro + lineStr;
	}

	slice(start = 0, end = this.original.length) {
		if (this.original.length !== 0) {
			while (start < 0) start += this.original.length;
			while (end < 0) end += this.original.length;
		}

		let result = '';

		// find start chunk
		let chunk = this.firstChunk;
		while (chunk && (chunk.start > start || chunk.end <= start)) {
			// found end chunk before start
			if (chunk.start < end && chunk.end >= end) {
				return result;
			}

			chunk = chunk.next;
		}

		if (chunk && chunk.edited && chunk.start !== start)
			throw new Error(`Cannot use replaced character ${start} as slice start anchor.`);

		const startChunk = chunk;
		while (chunk) {
			if (chunk.intro && (startChunk !== chunk || chunk.start === start)) {
				result += chunk.intro;
			}

			const containsEnd = chunk.start < end && chunk.end >= end;
			if (containsEnd && chunk.edited && chunk.end !== end)
				throw new Error(`Cannot use replaced character ${end} as slice end anchor.`);

			const sliceStart = startChunk === chunk ? start - chunk.start : 0;
			const sliceEnd = containsEnd ? chunk.content.length + end - chunk.end : chunk.content.length;

			result += chunk.content.slice(sliceStart, sliceEnd);

			if (chunk.outro && (!containsEnd || chunk.end === end)) {
				result += chunk.outro;
			}

			if (containsEnd) {
				break;
			}

			chunk = chunk.next;
		}

		return result;
	}

	// TODO deprecate this? not really very useful
	snip(start, end) {
		const clone = this.clone();
		clone.remove(0, start);
		clone.remove(end, clone.original.length);

		return clone;
	}

	_split(index) {
		if (this.byStart[index] || this.byEnd[index]) return;

		let chunk = this.lastSearchedChunk;
		const searchForward = index > chunk.end;

		while (chunk) {
			if (chunk.contains(index)) return this._splitChunk(chunk, index);

			chunk = searchForward ? this.byStart[chunk.end] : this.byEnd[chunk.start];
		}
	}

	_splitChunk(chunk, index) {
		if (chunk.edited && chunk.content.length) {
			// zero-length edited chunks are a special case (overlapping replacements)
			const loc = getLocator(this.original)(index);
			throw new Error(
				`Cannot split a chunk that has already been edited (${loc.line}:${loc.column} – "${chunk.original}")`,
			);
		}

		const newChunk = chunk.split(index);

		this.byEnd[index] = chunk;
		this.byStart[index] = newChunk;
		this.byEnd[newChunk.end] = newChunk;

		if (chunk === this.lastChunk) this.lastChunk = newChunk;

		this.lastSearchedChunk = chunk;
		return true;
	}

	toString() {
		let str = this.intro;

		let chunk = this.firstChunk;
		while (chunk) {
			str += chunk.toString();
			chunk = chunk.next;
		}

		return str + this.outro;
	}

	isEmpty() {
		let chunk = this.firstChunk;
		do {
			if (
				(chunk.intro.length && chunk.intro.trim()) ||
				(chunk.content.length && chunk.content.trim()) ||
				(chunk.outro.length && chunk.outro.trim())
			)
				return false;
		} while ((chunk = chunk.next));
		return true;
	}

	length() {
		let chunk = this.firstChunk;
		let length = 0;
		do {
			length += chunk.intro.length + chunk.content.length + chunk.outro.length;
		} while ((chunk = chunk.next));
		return length;
	}

	trimLines() {
		return this.trim('[\\r\\n]');
	}

	trim(charType) {
		return this.trimStart(charType).trimEnd(charType);
	}

	trimEndAborted(charType) {
		const rx = new RegExp((charType || '\\s') + '+$');

		this.outro = this.outro.replace(rx, '');
		if (this.outro.length) return true;

		let chunk = this.lastChunk;

		do {
			const end = chunk.end;
			const aborted = chunk.trimEnd(rx);

			// if chunk was trimmed, we have a new lastChunk
			if (chunk.end !== end) {
				if (this.lastChunk === chunk) {
					this.lastChunk = chunk.next;
				}

				this.byEnd[chunk.end] = chunk;
				this.byStart[chunk.next.start] = chunk.next;
				this.byEnd[chunk.next.end] = chunk.next;
			}

			if (aborted) return true;
			chunk = chunk.previous;
		} while (chunk);

		return false;
	}

	trimEnd(charType) {
		this.trimEndAborted(charType);
		return this;
	}
	trimStartAborted(charType) {
		const rx = new RegExp('^' + (charType || '\\s') + '+');

		this.intro = this.intro.replace(rx, '');
		if (this.intro.length) return true;

		let chunk = this.firstChunk;

		do {
			const end = chunk.end;
			const aborted = chunk.trimStart(rx);

			if (chunk.end !== end) {
				// special case...
				if (chunk === this.lastChunk) this.lastChunk = chunk.next;

				this.byEnd[chunk.end] = chunk;
				this.byStart[chunk.next.start] = chunk.next;
				this.byEnd[chunk.next.end] = chunk.next;
			}

			if (aborted) return true;
			chunk = chunk.next;
		} while (chunk);

		return false;
	}

	trimStart(charType) {
		this.trimStartAborted(charType);
		return this;
	}

	hasChanged() {
		return this.original !== this.toString();
	}

	_replaceRegexp(searchValue, replacement) {
		function getReplacement(match, str) {
			if (typeof replacement === 'string') {
				return replacement.replace(/\$(\$|&|\d+)/g, (_, i) => {
					// https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/String/replace#specifying_a_string_as_a_parameter
					if (i === '$') return '$';
					if (i === '&') return match[0];
					const num = +i;
					if (num < match.length) return match[+i];
					return `$${i}`;
				});
			} else {
				return replacement(...match, match.index, str, match.groups);
			}
		}
		function matchAll(re, str) {
			let match;
			const matches = [];
			while ((match = re.exec(str))) {
				matches.push(match);
			}
			return matches;
		}
		if (searchValue.global) {
			const matches = matchAll(searchValue, this.original);
			matches.forEach((match) => {
				if (match.index != null) {
					const replacement = getReplacement(match, this.original);
					if (replacement !== match[0]) {
						this.overwrite(
							match.index,
							match.index + match[0].length,
							replacement
						);
					}
				}
			});
		} else {
			const match = this.original.match(searchValue);
			if (match && match.index != null) {
				const replacement = getReplacement(match, this.original);
				if (replacement !== match[0]) {
					this.overwrite(
						match.index,
						match.index + match[0].length,
						replacement
					);
				}
			}
		}
		return this;
	}

	_replaceString(string, replacement) {
		const { original } = this;
		const index = original.indexOf(string);

		if (index !== -1) {
			this.overwrite(index, index + string.length, replacement);
		}

		return this;
	}

	replace(searchValue, replacement) {
		if (typeof searchValue === 'string') {
			return this._replaceString(searchValue, replacement);
		}

		return this._replaceRegexp(searchValue, replacement);
	}

	_replaceAllString(string, replacement) {
		const { original } = this;
		const stringLength = string.length;
		for (
			let index = original.indexOf(string);
			index !== -1;
			index = original.indexOf(string, index + stringLength)
		) {
			const previous = original.slice(index, index + stringLength);
			if (previous !== replacement)
				this.overwrite(index, index + stringLength, replacement);
		}

		return this;
	}

	replaceAll(searchValue, replacement) {
		if (typeof searchValue === 'string') {
			return this._replaceAllString(searchValue, replacement);
		}

		if (!searchValue.global) {
			throw new TypeError(
				'MagicString.prototype.replaceAll called with a non-global RegExp argument',
			);
		}

		return this._replaceRegexp(searchValue, replacement);
	}
}

// @ts-check
/** @typedef { import('estree').BaseNode} BaseNode */

/** @typedef {{
	skip: () => void;
	remove: () => void;
	replace: (node: BaseNode) => void;
}} WalkerContext */

class WalkerBase {
	constructor() {
		/** @type {boolean} */
		this.should_skip = false;

		/** @type {boolean} */
		this.should_remove = false;

		/** @type {BaseNode | null} */
		this.replacement = null;

		/** @type {WalkerContext} */
		this.context = {
			skip: () => (this.should_skip = true),
			remove: () => (this.should_remove = true),
			replace: (node) => (this.replacement = node)
		};
	}

	/**
	 *
	 * @param {any} parent
	 * @param {string} prop
	 * @param {number} index
	 * @param {BaseNode} node
	 */
	replace(parent, prop, index, node) {
		if (parent) {
			if (index !== null) {
				parent[prop][index] = node;
			} else {
				parent[prop] = node;
			}
		}
	}

	/**
	 *
	 * @param {any} parent
	 * @param {string} prop
	 * @param {number} index
	 */
	remove(parent, prop, index) {
		if (parent) {
			if (index !== null) {
				parent[prop].splice(index, 1);
			} else {
				delete parent[prop];
			}
		}
	}
}

// @ts-check

/** @typedef { import('estree').BaseNode} BaseNode */
/** @typedef { import('./walker.js').WalkerContext} WalkerContext */

/** @typedef {(
 *    this: WalkerContext,
 *    node: BaseNode,
 *    parent: BaseNode,
 *    key: string,
 *    index: number
 * ) => void} SyncHandler */

class SyncWalker extends WalkerBase {
	/**
	 *
	 * @param {SyncHandler} enter
	 * @param {SyncHandler} leave
	 */
	constructor(enter, leave) {
		super();

		/** @type {SyncHandler} */
		this.enter = enter;

		/** @type {SyncHandler} */
		this.leave = leave;
	}

	/**
	 *
	 * @param {BaseNode} node
	 * @param {BaseNode} parent
	 * @param {string} [prop]
	 * @param {number} [index]
	 * @returns {BaseNode}
	 */
	visit(node, parent, prop, index) {
		if (node) {
			if (this.enter) {
				const _should_skip = this.should_skip;
				const _should_remove = this.should_remove;
				const _replacement = this.replacement;
				this.should_skip = false;
				this.should_remove = false;
				this.replacement = null;

				this.enter.call(this.context, node, parent, prop, index);

				if (this.replacement) {
					node = this.replacement;
					this.replace(parent, prop, index, node);
				}

				if (this.should_remove) {
					this.remove(parent, prop, index);
				}

				const skipped = this.should_skip;
				const removed = this.should_remove;

				this.should_skip = _should_skip;
				this.should_remove = _should_remove;
				this.replacement = _replacement;

				if (skipped) return node;
				if (removed) return null;
			}

			for (const key in node) {
				const value = node[key];

				if (typeof value !== "object") {
					continue;
				} else if (Array.isArray(value)) {
					for (let i = 0; i < value.length; i += 1) {
						if (value[i] !== null && typeof value[i].type === 'string') {
							if (!this.visit(value[i], node, key, i)) {
								// removed
								i--;
							}
						}
					}
				} else if (value !== null && typeof value.type === "string") {
					this.visit(value, node, key, null);
				}
			}

			if (this.leave) {
				const _replacement = this.replacement;
				const _should_remove = this.should_remove;
				this.replacement = null;
				this.should_remove = false;

				this.leave.call(this.context, node, parent, prop, index);

				if (this.replacement) {
					node = this.replacement;
					this.replace(parent, prop, index, node);
				}

				if (this.should_remove) {
					this.remove(parent, prop, index);
				}

				const removed = this.should_remove;

				this.replacement = _replacement;
				this.should_remove = _should_remove;

				if (removed) return null;
			}
		}

		return node;
	}
}

// @ts-check

/** @typedef { import('estree').BaseNode} BaseNode */
/** @typedef { import('./sync.js').SyncHandler} SyncHandler */
/** @typedef { import('./async.js').AsyncHandler} AsyncHandler */

/**
 *
 * @param {BaseNode} ast
 * @param {{
 *   enter?: SyncHandler
 *   leave?: SyncHandler
 * }} walker
 * @returns {BaseNode}
 */
function walk(ast, { enter, leave }) {
	const instance = new SyncWalker(enter, leave);
	return instance.visit(ast, null);
}

function parseAttributes(str, start) {
    const attrs = [];
    const pattern = /([\w-$]+\b)(?:=(?:"([^"]*)"|'([^']*)'|(\S+)))?/g;
    let match;
    while ((match = pattern.exec(str)) !== null) {
        const attr = match[0];
        const name = match[1];
        const value = match[2] || match[3] || match[4];
        const attrStart = start + str.indexOf(attr);
        attrs[name] = value !== null && value !== void 0 ? value : name;
        attrs.push({
            type: 'Attribute',
            name,
            value: !value || [
                {
                    type: 'Text',
                    start: attrStart + attr.indexOf('=') + 1,
                    end: attrStart + attr.length,
                    raw: value
                }
            ],
            start: attrStart,
            end: attrStart + attr.length
        });
    }
    return attrs;
}
// Regex ensures that attributes with > characters in them still result in the content being matched correctly
const scriptRegex = /(<!--[^]*?-->)|(<script((?:\s+[^=>'"\/\s]+=(?:"[^"]*"|'[^']*'|[^>\s]+)|\s+[^=>'"\/\s]+)*\s*)>)([\S\s]*?)<\/script>/g;
const styleRegex = /(<!--[^]*?-->)|(<style((?:\s+[^=>'"\/\s]+=(?:"[^"]*"|'[^']*'|[^>\s]+)|\s+[^=>'"\/\s]+)*\s*)>)([\S\s]*?)<\/style>/g;
function toVerbatimNode(match, tag) {
    let content = match[4];
    if (!content) {
        // Keep tag and transform it like a regular element
        content = '';
    }
    const start = match.index + match[2].length;
    const end = start + content.length;
    const containerStart = match.index;
    const containerEnd = match.index + match[0].length;
    return {
        start: containerStart,
        end: containerEnd,
        name: tag,
        type: tag === 'style' ? 'Style' : 'Script',
        attributes: parseAttributes(match[3], containerStart + `<${tag}`.length),
        content: {
            type: 'Text',
            start,
            end,
            value: content,
            raw: content
        }
    };
}
/**
 * Find the next real script or style element at or after `from`.
 *
 * Both tags are searched in the same pass and the earlier match wins, so a
 * literal `<script>` or `<style>` substring inside the *other* kind of tag
 * (for example in a comment or a string) can never be mistaken for a real
 * start tag: whichever element actually opens first is matched first, and the
 * search then resumes past its end.
 */
function findNextVerbatimElement(htmlx, from) {
    let best = null;
    for (const [tag, exp] of [
        ['script', scriptRegex],
        ['style', styleRegex]
    ]) {
        exp.lastIndex = from;
        let match = null;
        while ((match = exp.exec(htmlx)) != null) {
            if (match[0].startsWith('<!--')) {
                // Tag is inside comment
                continue;
            }
            if (!best || match.index < best.node.start) {
                best = { node: toVerbatimNode(match, tag), nextIndex: exp.lastIndex };
            }
            break;
        }
    }
    return best;
}
function findVerbatimElements(htmlx) {
    const tags = [];
    let from = 0;
    let next;
    while ((next = findNextVerbatimElement(htmlx, from)) != null) {
        tags.push(next.node);
        from = next.nextIndex;
    }
    return tags;
}
function blankVerbatimContent(htmlx, verbatimElements) {
    let output = htmlx;
    for (const node of verbatimElements) {
        const content = node.content;
        if (content) {
            output =
                output.substring(0, content.start) +
                    output
                        .substring(content.start, content.end)
                        // blank out the content
                        .replace(/[^\n]/g, ' ')
                        // excess blank space can make the svelte parser very slow (sec->min). break it up with comments (works in style/script)
                        .replace(/[^\n][^\n][^\n][^\n]\n/g, '/**/\n') +
                    output.substring(content.end);
        }
    }
    return output;
}
function extractScriptTags(htmlx, options = {
    parse,
    svelte5Plus: Number(VERSION.split('.')[0]) >= 5
}) {
    var _a, _b, _c;
    const verbatimElements = findVerbatimElements(htmlx);
    let scripts = verbatimElements.filter((node) => node.name === 'script');
    if (scripts.length > 0) {
        try {
            const { htmlxAst } = parseHtmlx(htmlx, options.parse, {
                ...options,
                emitOnTemplateError: true
            });
            scripts = getTopLevelScriptTags(htmlxAst, verbatimElements);
        }
        catch (_d) {
            // Preserve script extraction for the mapper's fallback when the
            // template cannot be parsed, even with error recovery enabled.
        }
    }
    let module;
    let instance;
    for (const tag of scripts) {
        const attributeMap = {};
        for (const attr of tag.attributes) {
            attributeMap[attr.name] = attr.value === true || ((_c = (_b = (_a = attr.value) === null || _a === void 0 ? void 0 : _a[0]) === null || _b === void 0 ? void 0 : _b.raw) !== null && _c !== void 0 ? _c : '');
        }
        if (!module && (attributeMap.context === 'module' || attributeMap.module === true)) {
            module = toScriptTagInfo(tag, attributeMap);
        }
        else if (!instance) {
            instance = toScriptTagInfo(tag, attributeMap);
        }
    }
    return {
        module,
        instance
    };
}
/** Component scripts only, excluding verbatim tags nested in template content. */
function getTopLevelScriptTags(htmlxAst, tags) {
    // parseHtmlx appends every verbatim tag to the root, including nested scripts.
    const templateChildren = htmlxAst.children.filter((node) => node.type !== 'Script' && node.type !== 'Style');
    return tags.filter((tag) => tag.name === 'script' &&
        !templateChildren.some((node) => node.start <= tag.start && tag.end <= node.end));
}
function toScriptTagInfo(node, attributeMap) {
    return {
        start: node.start,
        end: node.end,
        content: {
            start: node.content.start,
            end: node.content.end
        },
        attributes: attributeMap
    };
}
function parseHtmlx(htmlx, parse, options) {
    var _a, _b;
    //Svelte tries to parse style and script tags which doesn't play well with typescript, so we blank them out.
    //HTMLx spec says they should just be retained after processing as is, so this is fine
    const verbatimElements = findVerbatimElements(htmlx);
    const deconstructed = blankVerbatimContent(htmlx, verbatimElements);
    //extract the html content parsed as htmlx this excludes our script and style tags
    const parsingCode = options.emitOnTemplateError && !options.svelte5Plus
        ? blankPossiblyErrorOperatorOrPropertyAccess(deconstructed)
        : deconstructed;
    const parsed = parse(parsingCode, options.svelte5Plus ? { loose: options.emitOnTemplateError } : undefined);
    const htmlxAst = parsed.html;
    htmlxAst._comments = (_b = (_a = parsed._comments) !== null && _a !== void 0 ? _a : parsed.comments) !== null && _b !== void 0 ? _b : [];
    //restore our script and style tags as nodes to maintain validity with HTMLx
    for (const s of verbatimElements) {
        htmlxAst.children.push(s);
        htmlxAst.start = Math.min(htmlxAst.start, s.start);
        htmlxAst.end = Math.max(htmlxAst.end, s.end);
    }
    return { htmlxAst, tags: verbatimElements };
}
const possibleOperatorOrPropertyAccess = new Set([
    '.',
    '?',
    '*',
    '~',
    '=',
    '<',
    '!',
    '&',
    '^',
    '|',
    ',',
    '+',
    '-'
]);
const id_char = /[\w$]/;
function blankPossiblyErrorOperatorOrPropertyAccess(htmlx) {
    let index = htmlx.indexOf('}');
    let lastIndex = 0;
    const { length } = htmlx;
    while (index < length && index >= 0) {
        let backwardIndex = index - 1;
        while (backwardIndex > lastIndex) {
            const char = htmlx.charAt(backwardIndex);
            if (possibleOperatorOrPropertyAccess.has(char)) {
                if (char === '!') {
                    // remove ! if it's at the beginning but not if it's used as the TS non-null assertion operator
                    let prev = backwardIndex - 1;
                    while (prev > lastIndex && htmlx.charAt(prev) === ' ') {
                        prev--;
                    }
                    if (id_char.test(htmlx.charAt(prev))) {
                        break;
                    }
                }
                const isPlusOrMinus = char === '+' || char === '-';
                const isIncrementOrDecrement = isPlusOrMinus && htmlx.charAt(backwardIndex - 1) === char;
                if (isIncrementOrDecrement) {
                    backwardIndex -= 2;
                    continue;
                }
                htmlx =
                    htmlx.substring(0, backwardIndex) + ' ' + htmlx.substring(backwardIndex + 1);
            }
            else if (!/\s/.test(char) && char !== ')' && char !== ']') {
                break;
            }
            backwardIndex--;
        }
        lastIndex = index;
        index = htmlx.indexOf('}', index + 1);
    }
    return htmlx;
}

/**
 * Removes comment altogether as it's unimportant for the output.
 *
 * In content mapper mode, `<!-- @ts-expect-error -->` and `<!-- @ts-ignore -->` become the same
 * TypeScript comment directive, mapped to the HTML comment. Like in TypeScript (and JSX), it's
 * line-based: it applies to the errors on the next line of the template (the template's line
 * structure is kept), not to a whole multi-line element or its children, and an unused
 * `@ts-expect-error` is reported on the HTML comment. Only a comment that ends its line counts: an
 * inline one (`<!-- @ts-ignore --><input ...>`) would apply to the next line instead of its element.
 */
function handleComment(str, node, spanMapGenerator) {
    var _a, _b;
    let replacement = '';
    if (spanMapGenerator && /^[ \t]*(?:\r?\n|$)/.test(str.original.slice(node.end))) {
        const directive = (_b = /^\s*@(ts-expect-error|ts-ignore)\b/.exec((_a = node.data) !== null && _a !== void 0 ? _a : '')) === null || _b === void 0 ? void 0 : _b[1];
        if (directive) {
            replacement = spanMapGenerator.mapGenerated(`/* @${directive} */`, [
                node.start,
                node.end
            ]);
        }
    }
    str.overwrite(node.start, node.end, replacement, { contentOnly: true });
}
/**
 * Handles comments that are directly before an element start tag and output them into the generated code as leading comments for the given node.
 * @param str The MagicString instance to operate on
 * @param node The node above which should be searched for a comment
 * @param ast The full Svelte AST
 */
function handleLeadingStartComment(str, node, ast) {
    var _a, _b;
    const comments = (_a = ast._comments) !== null && _a !== void 0 ? _a : [];
    if (!comments.length || ((_b = node.leadingComments) === null || _b === void 0 ? void 0 : _b.length)) {
        return;
    }
    const leadingComments = [];
    let searchEnd = node.start;
    for (let i = comments.length - 1; i >= 0; i--) {
        const comment = comments[i];
        if (comment.end > searchEnd) {
            continue;
        }
        if (!/^\s*$/.test(str.original.slice(comment.end, searchEnd))) {
            break;
        }
        leadingComments.unshift(comment);
        searchEnd = comment.start;
    }
    if (leadingComments.length) {
        for (const leading of leadingComments) {
            if (/\n[ \t]*$/.test(str.original.slice(Math.max(leading.start - 100, 0), leading.start))) {
                leading.newline = true;
            }
        }
        node.leadingComments = leadingComments;
    }
}
/**
 * Handles comments that are directly after the last node inside an element/component start tag
 * and output them into the generated code as trailing comments for the given node.
 */
function handleTrailingEndComment(str, node, parent, ast) {
    var _a, _b;
    const comments = (_a = ast._comments) !== null && _a !== void 0 ? _a : [];
    const attributes = parent.attributes;
    if (!comments.length || ((_b = node.trailingComments) === null || _b === void 0 ? void 0 : _b.length) || !(attributes === null || attributes === void 0 ? void 0 : attributes.length)) {
        return;
    }
    if (attributes[attributes.length - 1] !== node) {
        return;
    }
    const tag_end = str.original.indexOf('>', node.end);
    if (tag_end < 0) {
        return;
    }
    const trailingComments = [];
    let searchStart = node.end;
    for (const comment of comments) {
        if (comment.start < searchStart) {
            continue;
        }
        if (comment.end > tag_end) {
            break;
        }
        if (!/^\s*$/.test(str.original.slice(searchStart, comment.start))) {
            break;
        }
        trailingComments.push(comment);
        searchStart = comment.end;
    }
    if (!trailingComments.length) {
        return;
    }
    if (!/^\s*\/?\s*$/.test(str.original.slice(searchStart, tag_end))) {
        return;
    }
    for (const trailing of trailingComments) {
        if (/\n[ \t]*$/.test(str.original.slice(Math.max(trailing.start - 100, 0), trailing.start))) {
            trailing.newline = true;
        }
    }
    node.trailingComments = trailingComments;
}
function getLeadingCommentTransformation(node) {
    var _a;
    if (!((_a = node.leadingComments) === null || _a === void 0 ? void 0 : _a.length)) {
        return [];
    }
    const transformations = [];
    for (const comment of node.leadingComments) {
        if (comment.newline)
            transformations.push('\n');
        transformations.push([comment.start, comment.end]);
    }
    transformations.push('\n');
    return transformations;
}
function getTrailingCommentTransformation(node) {
    var _a;
    if (!((_a = node.trailingComments) === null || _a === void 0 ? void 0 : _a.length)) {
        return [];
    }
    const transformations = [];
    for (const comment of node.trailingComments) {
        transformations.push(comment.newline ? '\n' : ' ');
        transformations.push([comment.start, comment.end]);
    }
    transformations.push('\n');
    return transformations;
}

/**
 * use:xxx={params}   --->    __sveltets_2_ensureAction(xxx(svelte.mapElementTag('ParentNodeName'),(params)));
 */
function handleActionDirective(attr, element) {
    element.addAction(attr, getLeadingCommentTransformation(attr), getTrailingCommentTransformation(attr));
}

const IGNORE_START_COMMENT = '/*Ωignore_startΩ*/';
const IGNORE_END_COMMENT = '/*Ωignore_endΩ*/';
/** to tell tooling to ignore the character at this position; can for example be used to ignore everything starting at this position */
const IGNORE_POSITION_COMMENT = '/*Ωignore_positionΩ*/';
/**
 * Surrounds given string with a start/end comment which marks it
 * to be ignored by tooling.
 */
function surroundWithIgnoreComments(str) {
    return IGNORE_START_COMMENT + str + IGNORE_END_COMMENT;
}

const GENERATE_LENGTH = 1;
const ORIGINAL_LENGTH = 3;
const FEATURES_FLAGS = 5;
const QUOTE = '"'.charCodeAt(0);
const DEFAULT_MARKER_PREFIX = 'Ω#';
const DEFAULT_MARKER_REGEX = /\/\*Ω#(\d+)Ω\*\//g;
/**
 * Generates TypeScript 7's span map and diagnostic directives for the svelte2tsx output.
 *
 * - The base are the `Verbatim` runs (and 1-character atoms for edited chunks) derived from
 *   MagicString's mappings (`getHiresSegments`). Hints keyed by original offset (`addSourceSpan`,
 *   `ignoreMappingForPosition`) adjust them. That's fine for original text, which appears once.
 * - Generated code gets explicit segments where it's created: `mapGenerated` wraps it in marker
 *   comments with an id into a side table. The markers travel with the text through all `str.move`s
 *   and are read and stripped from the final text, so positions are exact. Explicit segments win
 *   over derived ones inside their range.
 * - Every `/*Ωignore_startΩ*\/…/*Ωignore_endΩ*\/` region becomes an `Ignore` directive over its
 *   final virtual range, except for the parts wrapped with `keepDiagnostics`.
 * - Original text marked with `ignoreDiagnosticsOf` gets an `Ignore` directive, too: for diagnostics
 *   that start there and that only exist because of how the code is used (e.g. the `$` label of `$:`).
 * - Authored text right after a one-character edit is its own `Verbatim` segment, instead of
 *   extending the edit's atom.
 *
 * Declaration mode (`mode: 'dts'`): TypeScript 7 composes declaration maps only through `Verbatim`
 * segments (`VirtualToOriginalPositionExact`), so there authored text must stay `Verbatim` wherever it
 * ends up: the atom of a one-character edit before authored text is dropped, and `mapCopy` maps
 * generated copies of authored text (prop names and types, generics, ...) verbatim to their origin.
 * Generated helper code stays unmapped.
 */
class SpanMapGenerator {
    constructor(original, options = {}) {
        this.original = original;
        this.spans = new Map();
        this.ignoreMappings = new Set();
        this.annotations = [];
        // Markers are stripped from the output; make sure user code can't contain one
        let prefix = DEFAULT_MARKER_PREFIX;
        while (original.includes('/*' + prefix)) {
            prefix = 'Ω' + prefix;
        }
        this.markerPrefix = prefix;
        this.markerRegex =
            prefix === DEFAULT_MARKER_PREFIX
                ? DEFAULT_MARKER_REGEX
                : new RegExp(`/\\*${prefix}(\\d+)Ω\\*/`, 'g');
        this.declarationMode = !!options.declarationMode;
    }
    /**
     * Add an identifier or literal span to the list of spans to be mapped.
     * The span is defined by its start and end positions in the original source code.
     */
    addSourceSpan(start, end, options) {
        this.spans.set(start, { end, features: options === null || options === void 0 ? void 0 : options.features });
    }
    ignoreMappingForPosition(start) {
        this.ignoreMappings.add(start);
    }
    /**
     * Returns `text` (generated code) marked so that it maps to `original`. With the default
     * `features: None`, the segment is invisible to all language features, but places the
     * diagnostics of `text` at `original` instead of reporting them as unmapped.
     */
    mapGenerated(text, [originalStart, originalEnd], features = SpanMapFeature.None) {
        return this.mark(text, {
            type: 'segment',
            originalStart,
            originalEnd,
            kind: SpanMapKind.Atom,
            features
        });
    }
    /**
     * Returns `text`, a copy of the original text at `originalStart`, marked so that it maps
     * verbatim to it with the given features (default `None`). Returns `text` unchanged if it
     * doesn't match the original text there.
     */
    mapVerbatim(text, originalStart, features = SpanMapFeature.None) {
        if (!text ||
            originalStart < 0 ||
            this.original.slice(originalStart, originalStart + text.length) !== text) {
            return text;
        }
        return this.mark(text, {
            type: 'segment',
            originalStart,
            originalEnd: originalStart + text.length,
            kind: SpanMapKind.Verbatim,
            features
        });
    }
    /**
     * Returns `text` marked so that the `Ignore` directive of a surrounding ignore region doesn't
     * apply to it: its diagnostics stay unmapped, for the post-processing of the language server.
     */
    keepDiagnostics(text) {
        return this.mark(text, { type: 'keepDiagnostics' });
    }
    /**
     * Ignores the diagnostics that start in the original text `[start, end)`, wherever it ends up in
     * the output (markers around it, which move with it). Must only be used where TypeScript can't
     * start a diagnostic the user needs to see.
     */
    ignoreDiagnosticsOf(str, start, end) {
        const id = this.annotations.push({ type: 'ignore' }) - 1;
        const marker = `/*${this.markerPrefix}${id}Ω*/`;
        // attached to the chunk itself, so that text inserted around it stays outside
        str.prependRight(start, marker);
        str.appendLeft(end, marker);
    }
    mark(text, annotation) {
        const id = this.annotations.push(annotation) - 1;
        const marker = `/*${this.markerPrefix}${id}Ω*/`;
        return marker + text + marker;
    }
    /**
     * Reads the markers from the final text, strips them, and returns the text, its span map and
     * its diagnostic directives
     */
    generate(str) {
        var _a;
        const marked = str.toString();
        const markers = this.readMarkers(marked);
        const shift = new PositionShift(markers.removed);
        const code = shift.apply(marked);
        const mappings = [];
        for (const mapping of overlay(this.deriveMappings(str, marked), markers.segments)) {
            const start = shift.map(mapping[0]);
            const length = shift.map(mapping[0] + mapping[1]) - start;
            if (length > 0) {
                mapping[0] = start;
                mapping[GENERATE_LENGTH] = length;
                // TS would format the virtual code and map the edits back into the Svelte file
                // (script indentation removed, `{x}` -> `{ x}`): never right for the original
                mapping[FEATURES_FLAGS] =
                    ((_a = mapping[FEATURES_FLAGS]) !== null && _a !== void 0 ? _a : SpanMapFeature.All) & ~SpanMapFeature.Formatting;
                mappings.push(mapping);
            }
        }
        const shiftRange = ([start, end]) => [shift.map(start), shift.map(end)];
        const directives = createIgnoreDirectives(code, markers.keep.map(shiftRange), markers.ignore.map(shiftRange), mappings);
        const checked = checkSpanMap(str.original, code, mappings, directives);
        return {
            code,
            mappings: checked.mappings,
            diagnosticDirectives: checked.directives.length
                ? { unusedExpectDirectiveDiagnostics: [], directives: checked.directives }
                : undefined,
            issues: checked.issues.length ? checked.issues : undefined,
            generateMap(options) {
                const map = str.generateDecodedMap(options);
                if (markers.removed.length) {
                    map.mappings = shift.applyToDecodedMappings(map.mappings, marked, code);
                }
                return new SourceMap(map);
            }
        };
    }
    readMarkers(marked) {
        const removed = [];
        const segments = [];
        const keep = [];
        const ignore = [];
        if (!this.annotations.length) {
            return { removed, segments, keep, ignore };
        }
        const open = new Map();
        this.markerRegex.lastIndex = 0;
        let match;
        while ((match = this.markerRegex.exec(marked))) {
            const id = Number(match[1]);
            const annotation = this.annotations[id];
            if (!annotation) {
                continue;
            }
            const start = match.index;
            const end = start + match[0].length;
            removed.push([start, end]);
            // start and end marker; the same marked text may occur more than once
            const textStart = open.get(id);
            if (textStart === undefined) {
                open.set(id, end);
                continue;
            }
            open.delete(id);
            if (textStart === start) {
                continue;
            }
            if (annotation.type === 'segment') {
                segments.push([
                    textStart,
                    start - textStart,
                    annotation.originalStart,
                    annotation.originalEnd - annotation.originalStart,
                    annotation.kind,
                    annotation.features
                ]);
            }
            else if (annotation.type === 'ignore') {
                ignore.push([textStart, start]);
            }
            else {
                keep.push([textStart, start]);
            }
        }
        return { removed, segments, keep, ignore };
    }
    /**
     * Derives the span map from MagicString's (hires) source map segments: runs of identical
     * characters become `Verbatim`, the first character of each edited chunk a 1-character `Atom`
     */
    deriveMappings(str, generatedCode) {
        const mappings = [];
        const { generated, original } = getHiresSegments(str);
        let current;
        for (let segmentIndex = 0; segmentIndex < generated.length; segmentIndex++) {
            const originalStart = original[segmentIndex];
            const generatedStart = generated[segmentIndex];
            if (this.ignoreMappings.has(originalStart)) {
                current = undefined;
                continue;
            }
            const sourceSpan = this.spans.get(originalStart);
            const sourceChar = str.original.charCodeAt(originalStart);
            const sameChar = generatedCode.charCodeAt(generatedStart) === sourceChar;
            if (sourceSpan && !sameChar) {
                // An edited first character with something prepended (`"on:click`): the
                // prepended text becomes an atom, the rest of the span stays verbatim
                if (segmentIndex + 1 < generated.length) {
                    const nextOriginalStart = original[segmentIndex + 1];
                    const nextGeneratedStart = generated[segmentIndex + 1];
                    if (nextOriginalStart === originalStart + 1 &&
                        generatedCode.charCodeAt(nextGeneratedStart - 1) === sourceChar &&
                        generatedCode.charCodeAt(nextGeneratedStart) ===
                            str.original.charCodeAt(nextOriginalStart)) {
                        const prependLength = nextGeneratedStart - generatedStart - 1;
                        if (prependLength > 0) {
                            mappings.push([
                                generatedStart,
                                prependLength,
                                originalStart,
                                0,
                                SpanMapKind.Atom
                            ]);
                        }
                        current = [
                            nextGeneratedStart - 1,
                            2,
                            originalStart,
                            2,
                            SpanMapKind.Verbatim
                        ];
                        addFlag(current, sourceSpan.features);
                        segmentIndex++;
                        mappings.push(current);
                        continue;
                    }
                }
                // The same for a one-character span (`"v` for the attribute `v`, where the next
                // segment follows generated text): without it the whole `"v` is one atom, and the
                // position after `v` has no exact mapping (no completions at `<Child v|`)
                if (sourceSpan.end === originalStart + 1 &&
                    generatedCode.charCodeAt(generatedStart) === QUOTE &&
                    generatedCode.charCodeAt(generatedStart + 1) === sourceChar) {
                    mappings.push([generatedStart, 1, originalStart, 0, SpanMapKind.Atom]);
                    current = [generatedStart + 1, 1, originalStart, 1, SpanMapKind.Verbatim];
                    addFlag(current, sourceSpan.features);
                    mappings.push(current);
                    continue;
                }
            }
            if (current &&
                sameChar &&
                segmentIndex > 0 &&
                originalStart === original[segmentIndex - 1] + 1 &&
                generatedStart === generated[segmentIndex - 1] + 1) {
                if (!isAfterAtom(current, generatedStart, originalStart)) {
                    current[GENERATE_LENGTH]++;
                    current[ORIGINAL_LENGTH]++;
                    continue;
                }
                // The authored text after a one-character edit (`"` → `<` before the generics)
                // becomes its own Verbatim segment below; as part of the atom, a position in it
                // would map to the start of the atom (no completions, hover, rename there).
                // Declaration mode drops the edit's atom (`current`): TS's declaration maps reject
                // a Verbatim position that touches an atom as ambiguous, which would drop the first
                // token (`T`). Elsewhere the atom stays, for diagnostics on the edit.
                if (this.declarationMode &&
                    mappings[mappings.length - 1] === current &&
                    current[0] + current[GENERATE_LENGTH] === generatedStart) {
                    mappings.pop();
                }
            }
            // An atom covers the whole first code point on each side, so that it doesn't end inside
            // a surrogate pair (text that starts with an emoji)
            current = [
                generatedStart,
                sameChar ? 1 : codePointLength(generatedCode, generatedStart),
                originalStart,
                sameChar ? 1 : codePointLength(str.original, originalStart),
                sameChar ? SpanMapKind.Verbatim : SpanMapKind.Atom
            ];
            addFlag(current, sourceSpan === null || sourceSpan === void 0 ? void 0 : sourceSpan.features);
            mappings.push(current);
        }
        return mappings;
    }
}
/**
 * Whether the position follows the whole of the atom `current` on both sides: the authored text after
 * a one-character edit (the quote before the generics, `}` → `;`), which becomes its own `Verbatim`
 * segment. A position inside the atom (its emoji) still extends it.
 */
function isAfterAtom(current, generatedStart, originalStart) {
    return (current[4] !== SpanMapKind.Verbatim &&
        generatedStart >= current[0] + current[GENERATE_LENGTH] &&
        originalStart >= current[2] + current[ORIGINAL_LENGTH]);
}
/**
 * The segments of MagicString's `hires` source map as offsets, without computing the map: per
 * character (line breaks included) for unedited chunks, at the start and at each further line
 * start for edited ones. Uses MagicString's chunk list, which isn't public API (MagicString is
 * bundled, so the version is fixed; the span map tests cover it).
 */
function getHiresSegments(str) {
    const generated = [];
    const original = [];
    const magicString = str;
    let position = magicString.intro.length;
    for (let chunk = magicString.firstChunk; chunk; chunk = chunk.next) {
        position += chunk.intro.length;
        const content = chunk.content;
        if (chunk.edited) {
            if (content.length) {
                generated.push(position);
                original.push(chunk.start);
                let lineEnd = content.indexOf('\n');
                while (lineEnd !== -1 && lineEnd < content.length - 1) {
                    generated.push(position + lineEnd + 1);
                    original.push(chunk.start);
                    lineEnd = content.indexOf('\n', lineEnd + 1);
                }
            }
        }
        else {
            for (let i = 0; i < content.length; i++) {
                generated.push(position + i);
                original.push(chunk.start + i);
            }
        }
        position += content.length + chunk.outro.length;
    }
    return { generated, original };
}
/**
 * Lays the explicit segments over the derived ones: inside an explicit segment's range, only it
 * counts. Explicit segments can be nested, then the inner one wins inside its range.
 */
function overlay(derived, explicit) {
    if (!explicit.length) {
        return derived;
    }
    let top = [];
    for (const segment of [...explicit].sort((a, b) => a[0] - b[0] || b[1] - a[1])) {
        top = top.flatMap((existing) => cut(existing, segment[0], segment[0] + segment[1]));
        top.push(segment);
    }
    top.sort((a, b) => a[0] - b[0]);
    const result = [];
    let first = 0;
    for (const segment of derived) {
        const end = segment[0] + segment[1];
        while (first < top.length && top[first][0] + top[first][1] <= segment[0]) {
            first++;
        }
        if (first >= top.length || top[first][0] >= end) {
            result.push(segment);
            continue;
        }
        let pieces = [segment];
        for (let i = first; i < top.length && top[i][0] < end; i++) {
            pieces = pieces.flatMap((piece) => cut(piece, top[i][0], top[i][0] + top[i][1]));
        }
        result.push(...pieces);
    }
    result.push(...top);
    return result.sort((a, b) => a[0] - b[0]);
}
/** Removes `[start, end)` from the virtual range of `segment` */
function cut(segment, start, end) {
    const segmentStart = segment[0];
    const segmentEnd = segmentStart + segment[1];
    if (end <= segmentStart || start >= segmentEnd) {
        return [segment];
    }
    const pieces = [];
    if (segmentStart < start) {
        pieces.push(slice(segment, segmentStart, start));
    }
    if (end < segmentEnd) {
        pieces.push(slice(segment, end, segmentEnd));
    }
    return pieces;
}
function slice(segment, from, to) {
    const [start, , originalStart, originalLength, kind, features] = segment;
    const result = kind === SpanMapKind.Verbatim
        ? [from, to - from, originalStart + from - start, to - from, kind]
        : [from, to - from, originalStart, originalLength, kind];
    addFlag(result, features);
    return result;
}
/** Maps positions of the text with markers to positions of the text without them */
class PositionShift {
    constructor(removed) {
        this.removed = removed;
        /** Characters removed up to and including each range */
        this.removedUntil = [];
        let total = 0;
        for (const [start, end] of removed) {
            total += end - start;
            this.removedUntil.push(total);
        }
    }
    map(position) {
        // last range starting before position
        let low = 0;
        let high = this.removed.length - 1;
        let index = -1;
        while (low <= high) {
            const mid = (low + high) >> 1;
            if (this.removed[mid][0] < position) {
                index = mid;
                low = mid + 1;
            }
            else {
                high = mid - 1;
            }
        }
        if (index === -1) {
            return position;
        }
        const [start, end] = this.removed[index];
        const removedBefore = index > 0 ? this.removedUntil[index - 1] : 0;
        return position >= end ? position - this.removedUntil[index] : start - removedBefore; // inside a removed range
    }
    apply(text) {
        if (!this.removed.length) {
            return text;
        }
        let result = '';
        let last = 0;
        for (const [start, end] of this.removed) {
            result += text.slice(last, start);
            last = end;
        }
        return result + text.slice(last);
    }
    /** Markers never contain line breaks, so only columns change */
    applyToDecodedMappings(mappings, textWithMarkers, text) {
        const lineStarts = getLineStarts(textWithMarkers);
        const newLineStarts = getLineStarts(text);
        return mappings.map((line, lineIndex) => line.map((segment) => {
            const column = this.map(lineStarts[lineIndex] + segment[0]) - newLineStarts[lineIndex];
            return [column, ...segment.slice(1)];
        }));
    }
}
/** Line starts the way MagicString counts lines */
function getLineStarts(text) {
    const starts = [0];
    let index = text.indexOf('\n');
    while (index !== -1) {
        starts.push(index + 1);
        index = text.indexOf('\n', index + 1);
    }
    return starts;
}
/**
 * One `Ignore` directive per ignore region, nested and adjacent regions merged, without the
 * `keep` ranges. Like TS6's `isInGeneratedCode`, a region without an end comment isn't ignored.
 * The `ignore` ranges (`ignoreDiagnosticsOf`) are merged in.
 */
function createIgnoreDirectives(code, keep, ignore, mappings) {
    const regions = [];
    let depth = 0;
    let regionStart = 0;
    let nextStart = code.indexOf(IGNORE_START_COMMENT);
    let nextEnd = code.indexOf(IGNORE_END_COMMENT);
    while (nextEnd !== -1) {
        if (nextStart !== -1 && nextStart < nextEnd) {
            if (depth++ === 0) {
                regionStart = nextStart;
            }
            nextStart = code.indexOf(IGNORE_START_COMMENT, nextStart + IGNORE_START_COMMENT.length);
            continue;
        }
        const regionEnd = nextEnd + IGNORE_END_COMMENT.length;
        if (depth > 0 && --depth === 0) {
            regions.push([regionStart, regionEnd]);
        }
        nextEnd = code.indexOf(IGNORE_END_COMMENT, regionEnd);
    }
    const sortedKeep = [...keep].sort((a, b) => a[0] - b[0]);
    const ranges = ignore.filter(([start, end]) => start < end);
    for (const region of regions) {
        ranges.push(...subtract(region, sortedKeep));
    }
    ranges.sort((a, b) => a[0] - b[0]);
    const merged = [];
    for (const range of ranges) {
        const last = merged[merged.length - 1];
        if (last && last[1] >= range[0]) {
            last[1] = Math.max(last[1], range[1]);
        }
        else {
            merged.push([...range]);
        }
    }
    const directives = [];
    let mappingIndex = 0;
    let anchor = 0;
    for (const [start, end] of merged) {
        // The original range is informational: where the generated code is attached
        while (mappingIndex < mappings.length &&
            mappings[mappingIndex][0] + mappings[mappingIndex][1] <= start) {
            anchor = mappings[mappingIndex][2] + mappings[mappingIndex][3];
            mappingIndex++;
        }
        directives.push([anchor, 0, start, end, DiagnosticDirectivePolicy.Ignore]);
    }
    return directives;
}
function subtract([start, end], holes) {
    const result = [];
    let current = start;
    for (const [holeStart, holeEnd] of holes) {
        if (holeEnd <= current || holeStart >= end) {
            continue;
        }
        if (holeStart > current) {
            result.push([current, holeStart]);
        }
        current = Math.max(current, holeEnd);
    }
    if (current < end) {
        result.push([current, end]);
    }
    return result;
}
/** Validates, and drops what's invalid (invalid segments, all directives if one is invalid) */
function checkSpanMap(original, code, mappings, directives) {
    const issues = [];
    const validMappings = [];
    let previousEnd = 0;
    for (const mapping of mappings) {
        const issue = getSegmentIssue(original, code, mapping, previousEnd);
        if (issue) {
            issues.push(`${issue}: ${JSON.stringify(mapping)}`);
        }
        else {
            validMappings.push(mapping);
            previousEnd = mapping[0] + mapping[1];
        }
    }
    let directiveIssue = false;
    previousEnd = 0;
    for (const directive of directives) {
        const issue = getDirectiveIssue(original, code, directive, previousEnd);
        if (issue) {
            issues.push(`${issue}: ${JSON.stringify(directive)}`);
            directiveIssue = true;
        }
        previousEnd = directive[3];
    }
    return { mappings: validMappings, directives: directiveIssue ? [] : directives, issues };
}
function getSegmentIssue(original, code, [virtualStart, virtualLength, originalStart, originalLength, kind, features], previousEnd) {
    if (!allNonNegativeInts(virtualStart, virtualLength, originalStart, originalLength)) {
        return 'invalid number';
    }
    if (virtualLength === 0) {
        return 'empty segment';
    }
    if (virtualStart < previousEnd) {
        return 'segment overlaps or is out of order';
    }
    if (virtualStart + virtualLength > code.length) {
        return 'virtual range out of bounds';
    }
    if (originalStart + originalLength > original.length) {
        return 'original range out of bounds';
    }
    if (splitsSurrogatePair(code, virtualStart) ||
        splitsSurrogatePair(code, virtualStart + virtualLength) ||
        splitsSurrogatePair(original, originalStart) ||
        splitsSurrogatePair(original, originalStart + originalLength)) {
        return 'segment splits a surrogate pair';
    }
    if (kind !== SpanMapKind.Verbatim && kind !== SpanMapKind.Atom && kind !== SpanMapKind.Alias) {
        return 'invalid kind';
    }
    if (features !== undefined && (!isNonNegativeInt(features) || features & ~SpanMapFeature.All)) {
        return 'invalid features';
    }
    if (kind === SpanMapKind.Verbatim) {
        if (virtualLength !== originalLength) {
            return 'verbatim text differs';
        }
        for (let i = 0; i < virtualLength; i++) {
            if (code.charCodeAt(virtualStart + i) !== original.charCodeAt(originalStart + i)) {
                return 'verbatim text differs';
            }
        }
    }
    return undefined;
}
function getDirectiveIssue(original, code, [originalStart, originalLength, virtualStart, virtualEnd, policy, index], previousEnd) {
    if (!allNonNegativeInts(originalStart, originalLength, virtualStart, virtualEnd)) {
        return 'invalid number';
    }
    if (virtualStart >= virtualEnd || virtualEnd > code.length) {
        return 'invalid virtual range';
    }
    if (virtualStart < previousEnd) {
        return 'directive overlaps or is out of order';
    }
    if (originalStart + originalLength > original.length) {
        return 'original range out of bounds';
    }
    if (policy !== DiagnosticDirectivePolicy.Ignore || index !== undefined) {
        // svelte2tsx only creates Ignore directives
        return 'unexpected policy';
    }
    return undefined;
}
function allNonNegativeInts(a, b, c, d) {
    return isNonNegativeInt(a) && isNonNegativeInt(b) && isNonNegativeInt(c) && isNonNegativeInt(d);
}
function isNonNegativeInt(value) {
    return Number.isInteger(value) && value >= 0;
}
/** Whether `offset` is between the two UTF-16 code units of a surrogate pair */
function splitsSurrogatePair(text, offset) {
    const high = text.charCodeAt(offset - 1);
    const low = text.charCodeAt(offset);
    return high >= 0xd800 && high <= 0xdbff && low >= 0xdc00 && low <= 0xdfff;
}
/** The number of UTF-16 code units of the character at `index` */
function codePointLength(text, index) {
    return splitsSurrogatePair(text, index + 1) ? 2 : 1;
}
function addFlag(span, features) {
    var _a;
    if (features !== undefined) {
        span[FEATURES_FLAGS] = ((_a = span[FEATURES_FLAGS]) !== null && _a !== void 0 ? _a : 0) | features;
    }
}
/** Returns `text` mapped to `original` (see `SpanMapGenerator.mapGenerated`) if span maps are generated */
function mapGenerated(spanMapGenerator, text, original, features) {
    return spanMapGenerator ? spanMapGenerator.mapGenerated(text, original, features) : text;
}
/**
 * Returns `text`, generated code that repeats the original text at `originalStart` (a prop name
 * or type copied into the props type, a type parameter copied into a signature, ...), marked so
 * that it maps verbatim to it. Only in declaration mode, where declaration maps need it; a type
 * checking span map would get duplicate references and rename locations from it. The segment
 * has no language features. Returns `text` unchanged if it isn't the original text there.
 */
function mapCopy(spanMapGenerator, text, originalStart) {
    if (!(spanMapGenerator === null || spanMapGenerator === void 0 ? void 0 : spanMapGenerator.declarationMode) || originalStart === undefined) {
        return text;
    }
    return spanMapGenerator.mapVerbatim(text, originalStart, SpanMapFeature.None);
}
var SpanMapKind;
(function (SpanMapKind) {
    /** Verbatim spans in virtual text have the same length and content as their counterparts in original text. */
    SpanMapKind[SpanMapKind["Verbatim"] = 0] = "Verbatim";
    /** Atom spans in virtual text may have different length and content than their counterparts in the original text. */
    SpanMapKind[SpanMapKind["Atom"] = 1] = "Atom";
    /** Alias spans in virtual text may have different length and content than their counterparts in the original text, but diagnostics display their original text. */
    SpanMapKind[SpanMapKind["Alias"] = 2] = "Alias";
})(SpanMapKind || (SpanMapKind = {}));
/** Controls which TypeScript language service features may use a span. */
var SpanMapFeature;
(function (SpanMapFeature) {
    SpanMapFeature[SpanMapFeature["None"] = 0] = "None";
    SpanMapFeature[SpanMapFeature["Hover"] = 1] = "Hover";
    SpanMapFeature[SpanMapFeature["SignatureHelp"] = 2] = "SignatureHelp";
    SpanMapFeature[SpanMapFeature["Completion"] = 4] = "Completion";
    SpanMapFeature[SpanMapFeature["Definition"] = 8] = "Definition";
    SpanMapFeature[SpanMapFeature["TypeDefinition"] = 16] = "TypeDefinition";
    SpanMapFeature[SpanMapFeature["Implementation"] = 32] = "Implementation";
    SpanMapFeature[SpanMapFeature["References"] = 64] = "References";
    SpanMapFeature[SpanMapFeature["DocumentHighlights"] = 128] = "DocumentHighlights";
    SpanMapFeature[SpanMapFeature["Rename"] = 256] = "Rename";
    SpanMapFeature[SpanMapFeature["CallHierarchy"] = 512] = "CallHierarchy";
    SpanMapFeature[SpanMapFeature["CodeActions"] = 1024] = "CodeActions";
    SpanMapFeature[SpanMapFeature["Formatting"] = 2048] = "Formatting";
    SpanMapFeature[SpanMapFeature["InlayHints"] = 4096] = "InlayHints";
    SpanMapFeature[SpanMapFeature["SemanticTokens"] = 8192] = "SemanticTokens";
    SpanMapFeature[SpanMapFeature["FoldingRanges"] = 16384] = "FoldingRanges";
    SpanMapFeature[SpanMapFeature["SelectionRanges"] = 32768] = "SelectionRanges";
    SpanMapFeature[SpanMapFeature["LinkedEditing"] = 65536] = "LinkedEditing";
    SpanMapFeature[SpanMapFeature["AutoInsert"] = 131072] = "AutoInsert";
    SpanMapFeature[SpanMapFeature["DocumentSymbols"] = 262144] = "DocumentSymbols";
    SpanMapFeature[SpanMapFeature["CodeLens"] = 524288] = "CodeLens";
    /** Enables every language service feature. This is the default when `features` is omitted. */
    SpanMapFeature[SpanMapFeature["All"] = 1048575] = "All";
})(SpanMapFeature || (SpanMapFeature = {}));
var DiagnosticDirectivePolicy;
(function (DiagnosticDirectivePolicy) {
    /** Drops TypeScript's semantic diagnostics that start in the virtual range */
    DiagnosticDirectivePolicy[DiagnosticDirectivePolicy["Ignore"] = 0] = "Ignore";
    /** Like `Ignore`, but reports `unusedExpectDirectiveDiagnostics[index]` if it drops nothing */
    DiagnosticDirectivePolicy[DiagnosticDirectivePolicy["Expect"] = 1] = "Expect";
})(DiagnosticDirectivePolicy || (DiagnosticDirectivePolicy = {}));

/**
 * Moves or inserts text to the specified end in order.
 * "In order" means that the transformation of the text before
 * the given position reads exactly what was moved/inserted
 * from left to right.
 * After the transformation is done, everything inside the start-end-range that was
 * not moved will be removed. If there's a delete position given, things will be moved
 * to the end first before getting deleted. This may ensure better mappings for auto completion
 * for example.
 * Note: If you need the last char to be mapped so that it follows the previous character,
 * you may need to find a different way because MagicString does not allow us to move a range
 * that goes from `start` to `end` to the `end` position.
 */
function transform(str, start, end, transformations, spanMapGenerator) {
    var _a, _b;
    const moves = [];
    let appendPosition = end;
    let ignoreNextString = false;
    let deletePos;
    let deleteDest;
    for (let i = 0; i < transformations.length; i++) {
        const transformation = transformations[i];
        if (typeof transformation === 'number') {
            deletePos = moves.length;
            deleteDest = transformation;
        }
        else if (typeof transformation === 'string') {
            if (!ignoreNextString) {
                str.appendLeft(appendPosition, transformation);
            }
            ignoreNextString = false;
        }
        else {
            const tStart = transformation[0];
            let tEnd = transformation[1];
            if (tStart === tEnd) {
                // zero-range selection, don't move, it would
                // cause bugs and isn't necessary anyway
                continue;
            }
            if (tEnd < end - 1 &&
                // TODO can we somehow make this more performant?
                !transformations.some((t) => typeof t !== 'string' && t[0] === tEnd)) {
                tEnd += 1;
                const next = transformations[i + 1];
                ignoreNextString = typeof next === 'string';
                // Do not append the next string, rather overwrite the next character. This ensures
                // that mappings of the string afterwards are not mapped to a previous character, making
                // mappings of ranges one character too short. If there's no string in the next transformation,
                // completely delete the first character afterwards. This also makes the mapping more correct,
                // so that autocompletion triggered on the last character works correctly.
                const overwrite = typeof next === 'string' ? next : '';
                str.overwrite(tEnd - 1, tEnd, overwrite, { contentOnly: true });
                spanMapGenerator === null || spanMapGenerator === void 0 ? void 0 : spanMapGenerator.ignoreMappingForPosition(tEnd - 1);
            }
            appendPosition = tEnd;
            moves.push([tStart, tEnd]);
        }
    }
    deletePos = deletePos !== null && deletePos !== void 0 ? deletePos : moves.length;
    for (let i = 0; i < deletePos; i++) {
        str.move(moves[i][0], moves[i][1], end);
    }
    let removeStart = start;
    const sortedMoves = [...moves].sort((t1, t2) => t1[0] - t2[0]);
    // Remove everything between the transformations up until the end position
    for (const transformation of sortedMoves) {
        if (removeStart < transformation[0]) {
            if (deletePos !== moves.length &&
                removeStart > deleteDest &&
                removeStart < end &&
                transformation[0] < end) {
                str.move(removeStart, transformation[0], end);
            }
            if (transformation[0] < end) {
                // Use one space because of hover etc: This will make map deleted characters to the whitespace
                str.overwrite(removeStart, transformation[0], ' ', { contentOnly: true });
            }
        }
        removeStart = transformation[1];
    }
    if (removeStart > end) {
        // Reset the end to the last transformation before the end if there were transformations after the end
        // so we still delete the correct range afterwards
        let idx = sortedMoves.findIndex((m) => m[0] > end) - 1;
        removeStart = (_b = (_a = sortedMoves[idx]) === null || _a === void 0 ? void 0 : _a[1]) !== null && _b !== void 0 ? _b : end;
    }
    if (removeStart < end) {
        // Completely delete the first character afterwards. This makes the mapping more correct,
        // so that autocompletion triggered on the last character works correctly.
        str.overwrite(removeStart, removeStart + 1, '', { contentOnly: true });
        removeStart++;
    }
    if (removeStart < end) {
        // Use one space because of hover etc: This will map deleted characters to the whitespace
        if (deletePos !== moves.length && removeStart > deleteDest && removeStart + 1 < end) {
            // Can only move stuff up to the end, not including, else we get a "cannot move inside itself" error
            str.move(removeStart, end - 1, end);
            str.overwrite(removeStart, end - 1, ' ', { contentOnly: true });
            str.overwrite(end - 1, end, '', { contentOnly: true });
        }
        else {
            str.overwrite(removeStart, end, ' ', { contentOnly: true });
        }
    }
    for (let i = deletePos; i < moves.length; i++) {
        // Can happen when there's not enough space left at the end of an unfininished element/component tag.
        // Better to leave potentially slightly disarranged code than fail loudly
        if (moves[i][1] >= end && moves[i][0] <= end)
            break;
        str.move(moves[i][0], moves[i][1], end);
    }
}
/**
 * Maps whitespace runs between attributes (and between the tag name and closing `>` / `/>`)
 * verbatim inside the generated props/attributes object literal with `SpanMapFeature.Completion`.
 * TS7 needs a mapped span inside `{ ... }` to offer prop/attribute completions on whitespace
 * (e.g. `<Component | />`, `<Component |/>`, `<Component prop={1} | />`), whereas the TS6
 * `overwrite(..., '')` trick produces a zero-length chunk that TS7's span map drops.
 */
function mapStartTagWhitespace(str, tagNameEnd, startTagEnd, isSelfclosing, attributes, spanMapGenerator, expressionEnd) {
    if (!spanMapGenerator || spanMapGenerator.declarationMode) {
        return [];
    }
    const original = str.original;
    let contentEnd = startTagEnd;
    if (isSelfclosing && original.slice(contentEnd - 2, contentEnd) === '/>') {
        contentEnd -= 2;
    }
    else if (original[contentEnd - 1] === '>') {
        contentEnd -= 1;
    }
    if (contentEnd <= tagNameEnd) {
        return [];
    }
    let scanStart = tagNameEnd;
    if (expressionEnd !== undefined && expressionEnd > scanStart && expressionEnd <= contentEnd) {
        scanStart = expressionEnd;
        while (scanStart < contentEnd && !/\s/.test(original[scanStart])) {
            scanStart++;
        }
    }
    const sortedAttrs = (attributes !== null && attributes !== void 0 ? attributes : [])
        .filter((attr) => attr.start >= scanStart && attr.end <= contentEnd)
        .sort((a, b) => a.start - b.start);
    const mapped = [];
    let cursor = scanStart;
    let mappedTrailingGap = false;
    const emitGap = (gapStart, gapEnd, isTrailing) => {
        if (gapEnd <= gapStart) {
            return;
        }
        const ws = original.slice(gapStart, gapEnd);
        if (!/^\s+$/.test(ws)) {
            return;
        }
        for (let i = gapStart; i < gapEnd; i++) {
            spanMapGenerator.ignoreMappingForPosition(i);
        }
        mapped.push(spanMapGenerator.mapVerbatim(ws, gapStart, SpanMapFeature.Completion));
        if (isTrailing) {
            mappedTrailingGap = true;
        }
    };
    for (const attr of sortedAttrs) {
        emitGap(cursor, attr.start, false);
        cursor = Math.max(cursor, attr.end);
    }
    emitGap(cursor, contentEnd, true);
    // Avoid a stray Atom on `/` or `>` stealing completion requests at `<Comp prop={1} |/>`
    // (the exclusive end of the trailing mapped whitespace).
    if (mappedTrailingGap && contentEnd < startTagEnd) {
        spanMapGenerator.ignoreMappingForPosition(contentEnd);
    }
    return mapped;
}
/**
 * Surrounds given range with a prefix and suffix. This is benefitial
 * for better mappings in some cases. Example: If we transform `foo` to `"foo"`
 * and if TS underlines the whole `"foo"`, we need to make sure that the quotes
 * are also mapped to the correct positions.
 * Returns the input start/end transformation for convenience.
 */
function surroundWith(str, [start, end], prefix, suffix) {
    if (start + 1 === end) {
        str.overwrite(start, end, `${prefix}${str.original.charAt(start)}${suffix}`, {
            contentOnly: true
        });
    }
    else {
        str.overwrite(start, start + 1, `${prefix}${str.original.charAt(start)}`, {
            contentOnly: true
        });
        str.overwrite(end - 1, end, `${str.original.charAt(end - 1)}${suffix}`, {
            contentOnly: true
        });
    }
    return [start, end];
}
/**
 * Returns the [start, end] indexes of a directive (action,animation,etc) name.
 * Example: use:foo --> [startOfFoo, endOfFoo]
 */
function getDirectiveNameStartEndIdx(str, node) {
    const colonIdx = str.original.indexOf(':', node.start);
    return [colonIdx + 1, colonIdx + 1 + `${node.name}`.length];
}
const directiveMappingFeatures = SpanMapFeature.Definition |
    SpanMapFeature.References |
    SpanMapFeature.Rename |
    SpanMapFeature.Completion |
    SpanMapFeature.Hover |
    SpanMapFeature.DocumentHighlights |
    SpanMapFeature.CodeActions |
    SpanMapFeature.SemanticTokens |
    SpanMapFeature.SelectionRanges;
/**
 * `use:action`, `transition:fn`, `animate:fn`: maps the name with the directive features, and the
 * generated `svelteHTML.mapElementTag('div')` argument (returned) to the name, so that errors about
 * the element type land there
 */
function addDirectiveNameMapping(spanMapGenerator, nameRange, mapElement) {
    const [start, end] = nameRange;
    spanMapGenerator === null || spanMapGenerator === void 0 ? void 0 : spanMapGenerator.addSourceSpan(start, end, {
        features: directiveMappingFeatures
    });
    return mapGenerated(spanMapGenerator, mapElement, nameRange);
}
/**
 * Removes characters from the string that are invalid for TS variable names.
 * Careful: This does not check if the leading character
 * is valid (numerical values aren't for example).
 */
function sanitizePropName(name) {
    return name
        .split('')
        .map((char) => (/[0-9A-Za-z$_]/.test(char) ? char : '_'))
        .join('');
}
/**
 * Check if there's a member access trailing behind given expression and if yes,
 * bump the position to include it.
 * Usually it's there because of the preprocessing we do before we let Svelte parse the template.
 */
function withTrailingPropertyAccess(originalText, position) {
    let index = position;
    while (index < originalText.length) {
        const char = originalText[index];
        if (!char.trim()) {
            index++;
            continue;
        }
        if (char === '.') {
            return index + 1;
        }
        if (char === '?' && originalText[index + 1] === '.') {
            return index + 2;
        }
        break;
    }
    return position;
}
function rangeWithTrailingPropertyAccess(originalText, node) {
    return [node.start, withTrailingPropertyAccess(originalText, node.end)];
}
function unwrapTypescriptNode(node) {
    while (isTypescriptNode(node)) {
        node = node.expression;
    }
    return node;
}
/**
 * Get the end of the node, excluding the type annotation
 */
function getEnd(node) {
    var _a, _b;
    const unwrapped = unwrapTypescriptNode(node);
    return (_b = (_a = unwrapped.typeAnnotation) === null || _a === void 0 ? void 0 : _a.start) !== null && _b !== void 0 ? _b : unwrapped.end;
}
function isTypescriptNode(node) {
    return (node.type === 'TSAsExpression' ||
        node.type === 'TSSatisfiesExpression' ||
        node.type === 'TSNonNullExpression');
}
/**
 * Returns `true` if the given block is implicitly closed, which could be the case in loose parsing mode.
 * E.g.:
 * ```html
 * <div>
 *   {#if x}
 * </div>
 * ```
 * @param end
 * @param block
 * @returns
 */
function isImplicitlyClosedBlock(end, block) {
    var _a, _b;
    return end < ((_b = (_a = block.children[block.children.length - 1]) === null || _a === void 0 ? void 0 : _a.end) !== null && _b !== void 0 ? _b : block.expression.end);
}

/**
 * animate:xxx(yyy)   --->   __sveltets_2_ensureAnimation(xxx(svelte.mapElementTag('..'),__sveltets_2_AnimationMove,(yyy)));
 */
function handleAnimateDirective(str, attr, element, spanMapGenerator) {
    const trailingComments = getTrailingCommentTransformation(attr);
    const nameRange = getDirectiveNameStartEndIdx(str, attr);
    const mapElement = addDirectiveNameMapping(spanMapGenerator, nameRange, `${element.typingsNamespace}.mapElementTag('${element.tagName}')`);
    const transformations = [
        ...getLeadingCommentTransformation(attr),
        '__sveltets_2_ensureAnimation(',
        nameRange,
        `(${mapElement},__sveltets_2_AnimationMove`
    ];
    if (attr.expression) {
        transformations.push(',(', rangeWithTrailingPropertyAccess(str.original, attr.expression), ')');
    }
    transformations.push('));', ...trailingComments);
    element.appendToStartEnd(transformations);
}

var svgAttributes = 'accent-height accumulate additive alignment-baseline allowReorder alphabetic amplitude arabic-form ascent attributeName attributeType autoReverse azimuth baseFrequency baseline-shift baseProfile bbox begin bias by calcMode cap-height class clip clipPathUnits clip-path clip-rule color color-interpolation color-interpolation-filters color-profile color-rendering contentScriptType contentStyleType cursor cx cy d decelerate descent diffuseConstant direction display divisor dominant-baseline dur dx dy edgeMode elevation enable-background end exponent externalResourcesRequired fill fill-opacity fill-rule filter filterRes filterUnits flood-color flood-opacity font-family font-size font-size-adjust font-stretch font-style font-variant font-weight format from fr fx fy g1 g2 glyph-name glyph-orientation-horizontal glyph-orientation-vertical glyphRef gradientTransform gradientUnits hanging height href horiz-adv-x horiz-origin-x id ideographic image-rendering in in2 intercept k k1 k2 k3 k4 kernelMatrix kernelUnitLength kerning keyPoints keySplines keyTimes lang lengthAdjust letter-spacing lighting-color limitingConeAngle local marker-end marker-mid marker-start markerHeight markerUnits markerWidth mask maskContentUnits maskUnits mathematical max media method min mode name numOctaves offset onabort onactivate onbegin onclick onend onerror onfocusin onfocusout onload onmousedown onmousemove onmouseout onmouseover onmouseup onrepeat onresize onscroll onunload opacity operator order orient orientation origin overflow overline-position overline-thickness panose-1 paint-order pathLength patternContentUnits patternTransform patternUnits pointer-events points pointsAtX pointsAtY pointsAtZ preserveAlpha preserveAspectRatio primitiveUnits r radius refX refY rendering-intent repeatCount repeatDur requiredExtensions requiredFeatures restart result rotate rx ry scale seed shape-rendering slope spacing specularConstant specularExponent speed spreadMethod startOffset stdDeviation stemh stemv stitchTiles stop-color stop-opacity strikethrough-position strikethrough-thickness string stroke stroke-dasharray stroke-dashoffset stroke-linecap stroke-linejoin stroke-miterlimit stroke-opacity stroke-width style surfaceScale systemLanguage tabindex tableValues target targetX targetY text-anchor text-decoration text-rendering textLength to transform type u1 u2 underline-position underline-thickness unicode unicode-bidi unicode-range units-per-em v-alphabetic v-hanging v-ideographic v-mathematical values version vert-adv-y vert-origin-x vert-origin-y viewBox viewTarget visibility width widths word-spacing writing-mode x x-height x1 x2 xChannelSelector xlink:actuate xlink:arcrole xlink:href xlink:role xlink:show xlink:title xlink:type xml:base xml:lang xml:space y y1 y2 yChannelSelector z zoomAndPan'.split(' ');

const voidTags = 'area,base,br,col,embed,hr,img,input,link,meta,param,source,track,wbr'.split(',');
/**
 * Handles HTML elements as well as svelte:options, svelte:head, svelte:window, svelte:body, svelte:element
 *
 * Children of this element should call the methods on this class to add themselves to the correct
 * position within the transformation.
 *
 * The transformation result does not have anything to do with HTMLx, it instead uses plan JS,
 * leveraging scoped blocks (`{ ... }`). Each element is transformed to something that is
 * contained in such a block. This ensures we can declare variables inside that do not leak
 * to the outside while preserving TypeScript's control flow.
 *
 * A transformation reads for example like this:
 * ```
 * // before
 * <div class={foo} />
 * // after
 * { const $$_div = __sveltets_2_createElement("div", {"class": foo,}); }
 * ```
 */
class Element {
    get name() {
        this.referencedName = true;
        return this._name;
    }
    /**
     * @param str The MagicString instance used to manipulate the text
     * @param node The Svelte AST node that represents this element
     * @param typingsNamespace Determines which namespace to use for the createElement function
     * @param parent The Svelte AST parent node
     */
    constructor(str, node, typingsNamespace, spanMapGenerator, parent) {
        this.str = str;
        this.node = node;
        this.typingsNamespace = typingsNamespace;
        this.spanMapGenerator = spanMapGenerator;
        this.parent = parent;
        this.startEndTransformation = ['});'];
        /** Content mapper mode: the keys of the attributes so far, and the repeated ones (see `addAttribute`) */
        this.attributeKeys = new Set();
        this.repeatedAttributesTransformation = [];
        this.attrsTransformation = [];
        this.actionsTransformation = [];
        this.actionIdentifiers = [];
        this.endTransformation = [];
        // Add const $$xxx = ... only if the variable name is actually used
        // in order to prevent "$$xxx is defined but never used" TS hints
        this.referencedName = false;
        if (parent) {
            parent.child = this;
        }
        this.tagName = this.node.name === 'svelte:body' ? 'body' : this.node.name;
        this.isSelfclosing = this.computeIsSelfclosing();
        this.startTagStart = this.node.start;
        this.startTagEnd = this.computeStartTagEnd();
        const tagEnd = (this.tagNameEnd = this.startTagStart + this.node.name.length + 1);
        // Ensure deleted characters are mapped to the attributes object so we
        // get autocompletion when triggering it on a whitespace.
        if (/\s/.test(str.original.charAt(tagEnd))) {
            this.attrsTransformation.push(tagEnd);
            this.attrsTransformation.push([tagEnd, tagEnd + 1]);
            // Overwrite necessary or else we get really weird mappings
            this.str.overwrite(tagEnd, tagEnd + 1, '', { contentOnly: true });
        }
        switch (this.node.name) {
            // Although not everything that is possible to add to Element
            // is valid on the special svelte elements,
            // we still also handle them here and let the Svelte parser handle invalid
            // cases. For us it doesn't make a difference to a normal HTML element.
            case 'svelte:options':
            case 'svelte:head':
            case 'svelte:window':
            case 'svelte:body':
            case 'svelte:fragment': {
                // remove the colon: svelte:xxx -> sveltexxx
                const nodeName = `svelte${this.node.name.substring(7)}`;
                this._name = '$$_' + nodeName + this.computeDepth();
                break;
            }
            case 'svelte:element': {
                this._name = '$$_svelteelement' + this.computeDepth();
                break;
            }
            case 'slot': {
                this._name = '$$_slot' + this.computeDepth();
                break;
            }
            default: {
                this._name = '$$_' + sanitizePropName(this.node.name) + this.computeDepth();
                break;
            }
        }
    }
    /**
     * attribute={foo}  -->  "attribute": foo,
     *
     * In content mapper mode, an attribute whose `key` was seen before on this element (repeated event
     * handlers, which Svelte allows, or duplicate attributes, which the Svelte compiler reports) gets
     * its own `createElement` call after the element's, so it's checked like the first one without
     * TypeScript reporting duplicate properties (1117; TS6 filters that afterwards). Known limit: that
     * call lacks the element's other attributes, action-provided events and a dynamic tag (see
     * `content-mapper-overrides.md` in the language server's tests).
     * @param name Attribute name
     * @param value Attribute value, if present. If not present, this is treated as a shorthand attribute
     * @param key The property name, for attributes that may repeat (attributes and event handlers)
     */
    addAttribute(name, value, key) {
        const property = value ? [...name, ':', ...value, ','] : [...name, ','];
        if (this.spanMapGenerator && key !== undefined && this.node.name !== 'slot') {
            if (this.attributeKeys.has(key)) {
                const tag = this.node.name === 'svelte:element' ? '""' : JSON.stringify(this.node.name);
                this.repeatedAttributesTransformation.push(`${this.typingsNamespace}.createElement(${tag}, {`, ...property, '});');
                return;
            }
            this.attributeKeys.add(key);
        }
        this.attrsTransformation.push(...property);
    }
    /**
     * Handle the slot of `<... slot=".." />`
     * @param transformation Slot name transformation
     */
    addSlotName(transformation) {
        this.slotLetsTransformation = this.slotLetsTransformation || [[], []];
        this.slotLetsTransformation[0] = transformation;
    }
    /**
     * Handle the let: of `<... let:xx={yy} />`
     * @param transformation Let transformation
     */
    addSlotLet(transformation) {
        this.slotLetsTransformation = this.slotLetsTransformation || [['default'], []];
        this.slotLetsTransformation[1].push(...transformation, ',');
    }
    addAction(attr, leadingComments = [], trailingComments = []) {
        const id = `$$action_${this.actionIdentifiers.length}`;
        this.actionIdentifiers.push(id);
        if (!this.actionsTransformation.length) {
            this.actionsTransformation.push('{');
        }
        const nameRange = getDirectiveNameStartEndIdx(this.str, attr);
        const mapElement = addDirectiveNameMapping(this.spanMapGenerator, nameRange, `${this.typingsNamespace}.mapElementTag('${this.tagName}')`);
        this.actionsTransformation.push(...leadingComments, `const ${id} = __sveltets_2_ensureAction(`, nameRange, `(${mapElement}`);
        if (attr.expression) {
            this.actionsTransformation.push(',(', rangeWithTrailingPropertyAccess(this.str.original, attr.expression), ')');
        }
        this.actionsTransformation.push('));', ...trailingComments);
    }
    /**
     * Add something right after the start tag end.
     */
    appendToStartEnd(value) {
        this.startEndTransformation.push(...value);
    }
    performTransformation() {
        var _a;
        this.endTransformation.push('}');
        if (this.repeatedAttributesTransformation.length) {
            // right after the element's `createElement(...});`
            this.startEndTransformation.splice(1, 0, ...this.repeatedAttributesTransformation);
        }
        const slotLetTransformation = [];
        if (this.slotLetsTransformation) {
            const dummyParameter = this.spanMapGenerator ? '' : '$$_$$';
            const dummyDestructuringParameter = this.spanMapGenerator
                ? ''
                : surroundWithIgnoreComments(dummyParameter) + ',';
            if (this.slotLetsTransformation[0][0] === 'default') {
                slotLetTransformation.push(
                // add dummy destructuring parameter because if all parameters are unused,
                // the mapping will be confusing, because TS will highlight the whole destructuring
                `{const {${dummyDestructuringParameter}`, ...this.slotLetsTransformation[1], `} = ${this.parent.name}.$$slot_def.default;${dummyParameter};`);
            }
            else {
                slotLetTransformation.push(
                // See comment above
                `{const {${dummyDestructuringParameter}`, ...this.slotLetsTransformation[1], `} = ${this.parent.name}.$$slot_def["`, ...this.slotLetsTransformation[0], '"];' + dummyParameter + ';');
            }
            this.endTransformation.push('}');
        }
        if (this.actionIdentifiers.length) {
            this.endTransformation.push('}');
        }
        const tagExpressionEnd = typeof this.node.tag === 'object' ? (_a = this.node.tag) === null || _a === void 0 ? void 0 : _a.end : undefined;
        const whitespaceAttrs = mapStartTagWhitespace(this.str, this.tagNameEnd, this.startTagEnd, this.isSelfclosing, this.node.attributes, this.spanMapGenerator, tagExpressionEnd);
        if (this.isSelfclosing) {
            // The transformation is the whole start tag + <, ex: <span
            // To avoid the end tag transform being moved to before the tag name,
            // manually remove the first character and let the `transform` function skip removing unused
            let transformEnd = this.startTagEnd;
            if (this.str.original[transformEnd - 1] !== '>' &&
                (transformEnd === this.tagNameEnd || transformEnd === this.tagNameEnd + 1)) {
                transformEnd = this.startTagStart;
                this.str.remove(this.startTagStart, this.startTagStart + 1);
            }
            transform(this.str, this.startTagStart, transformEnd, [
                // Named slot transformations go first inside a outer block scope because
                // <div let:xx {x} /> means "use the x of let:x", and without a separate
                // block scope this would give a "used before defined" error
                ...slotLetTransformation,
                ...this.actionsTransformation,
                ...this.getStartTransformation(),
                ...this.attrsTransformation,
                ...whitespaceAttrs,
                ...this.startEndTransformation,
                ...this.endTransformation
            ], this.spanMapGenerator);
        }
        else {
            transform(this.str, this.startTagStart, this.startTagEnd, [
                ...slotLetTransformation,
                ...this.actionsTransformation,
                ...this.getStartTransformation(),
                ...this.attrsTransformation,
                ...whitespaceAttrs,
                ...this.startEndTransformation
            ], this.spanMapGenerator);
            const closingTag = this.str.original.substring(this.str.original.lastIndexOf('</', this.node.end - 1) + 2, this.node.end - 1);
            const tagEndIdx = this.str.original
                .substring(this.node.start, this.node.end)
                .lastIndexOf(`</${this.node.name}`);
            // tagEndIdx === -1 happens in situations of unclosed tags like `<p>fooo <p>anothertag</p>`
            const endStart = tagEndIdx === -1 || closingTag.trim() !== this.node.name
                ? this.node.end
                : tagEndIdx + this.node.start;
            transform(this.str, endStart, this.node.end, this.endTransformation, this.spanMapGenerator);
        }
    }
    isCustomElement() {
        var _a, _b, _c;
        if (this.tagName.includes('-')) {
            return true;
        }
        if ((_c = (_b = (_a = this.node.attributes) === null || _a === void 0 ? void 0 : _a.find((a) => a.name === 'is')) === null || _b === void 0 ? void 0 : _b.value[0]) === null || _c === void 0 ? void 0 : _c.data.includes('-')) {
            return true;
        }
        return false;
    }
    getStartTransformation() {
        var _a, _b;
        const createElement = `${this.typingsNamespace}.createElement`;
        const addActions = () => {
            if (this.actionIdentifiers.length) {
                return `, __sveltets_2_union(${this.actionIdentifiers.join(',')})`;
            }
            else {
                return '';
            }
        };
        let createElementStatement;
        switch (this.node.name) {
            // Although not everything that is possible to add to Element
            // is valid on the special svelte elements,
            // we still also handle them here and let the Svelte parser handle invalid
            // cases. For us it doesn't make a difference to a normal HTML element.
            case 'svelte:options':
            case 'svelte:head':
            case 'svelte:window':
            case 'svelte:body':
            case 'svelte:fragment': {
                createElementStatement = [`${createElement}("${this.node.name}"${addActions()}, {`];
                break;
            }
            case 'svelte:element': {
                const nodeName = this.node.tag
                    ? typeof this.node.tag !== 'string'
                        ? [this.node.tag.start, this.node.tag.end]
                        : `"${this.node.tag}"`
                    : '""';
                createElementStatement = [`${createElement}(`, nodeName, `${addActions()}, {`];
                break;
            }
            case 'slot': {
                // If the element is a <slot> tag, create the element with the createSlot-function
                // which is created inside createRenderFunction.ts to check that the name and attributes
                // of the slot tag are correct. The check will error if the user defined $$Slots
                // and the slot definition or its attributes contradict that type definition.
                const slotName = ((_b = (_a = this.node.attributes) === null || _a === void 0 ? void 0 : _a.find((a) => a.name === 'name')) === null || _b === void 0 ? void 0 : _b.value[0]) ||
                    'default';
                createElementStatement = [
                    '__sveltets_createSlot(',
                    typeof slotName === 'string'
                        ? `"${slotName}"`
                        : surroundWith(this.str, [slotName.start, slotName.end], '"', '"'),
                    ', {'
                ];
                break;
            }
            default: {
                createElementStatement = [
                    `${createElement}("`,
                    [this.node.start + 1, this.tagNameEnd],
                    `"${addActions()}, {`
                ];
                break;
            }
        }
        if (this.referencedName) {
            createElementStatement[0] = `const ${this._name} = ` + createElementStatement[0];
        }
        createElementStatement[0] = `{ ${createElementStatement[0]}`;
        return createElementStatement;
    }
    computeStartTagEnd() {
        var _a;
        if ((_a = this.node.children) === null || _a === void 0 ? void 0 : _a.length) {
            return this.node.children[0].start;
        }
        return this.isSelfclosing
            ? this.node.end
            : this.str.original.lastIndexOf('>', this.node.end - 2) + 1;
    }
    computeIsSelfclosing() {
        var _a;
        if (this.str.original[this.node.end - 2] === '/' || voidTags.includes(this.node.name)) {
            return true;
        }
        return (!((_a = this.node.children) === null || _a === void 0 ? void 0 : _a.length) &&
            // Paranoid check because theoretically there could be other void
            // tags in different namespaces other than HTML
            !this.str.original
                .substring(this.node.start, this.node.end)
                .match(new RegExp(`</${this.node.name}\\s*>$`)));
    }
    computeDepth() {
        let idx = 0;
        let parent = this.parent;
        while (parent) {
            parent = parent.parent;
            idx++;
        }
        return idx;
    }
}

// mainly excluding semantic tokens and type definition
const componentNameFlags = SpanMapFeature.Hover |
    SpanMapFeature.Completion |
    SpanMapFeature.Definition |
    SpanMapFeature.Implementation |
    SpanMapFeature.References |
    SpanMapFeature.DocumentHighlights |
    SpanMapFeature.Rename |
    SpanMapFeature.CallHierarchy |
    SpanMapFeature.CodeActions |
    SpanMapFeature.SelectionRanges |
    SpanMapFeature.DocumentSymbols;
/**
 * Handles Svelte components as well as svelte:self and svelte:component
 *
 * Children of this element should call the methods on this class to add themselves to the correct
 * position within the transformation.
 *
 * The transformation result does not have anything to do with HTMLx, it instead uses plan JS,
 * leveraging scoped blocks (`{ ... }`). Each element is transformed to something that is
 * contained in such a block. This ensures we can declare variables inside that do not leak
 * to the outside while preserving TypeScript's control flow.
 *
 * A transformation reads for example like this:
 * ```
 * // before
 * <Comp prop={foo} />
 * // after
 * { const $$_Comp = new Comp({ target: __sveltets_2_any(), props: {"prop": foo,}}); }
 * ```
 */
class InlineComponent {
    get name() {
        if (this.addNameConstDeclaration) {
            this.addNameConstDeclaration();
            this.addNameConstDeclaration = undefined;
        }
        return this._name;
    }
    constructor(str, node, spanMapGenerator, parent) {
        this.str = str;
        this.node = node;
        this.spanMapGenerator = spanMapGenerator;
        this.parent = parent;
        this.startTransformation = [];
        this.startEndTransformation = [];
        this.propsTransformation = [];
        this.eventsTransformation = [];
        this.snippetPropsTransformation = [];
        this.endTransformation = [];
        if (parent) {
            parent.child = this;
        }
        this.isSelfclosing = this.computeIsSelfclosing();
        this.startTagStart = this.node.start;
        this.startTagEnd = this.computeStartTagEnd();
        const tagEnd = (this.tagNameEnd = this.startTagStart + this.node.name.length + 1);
        // Ensure deleted characters are mapped to the attributes object so we
        // get autocompletion when triggering it on a whitespace.
        if (/\s/.test(str.original.charAt(tagEnd))) {
            this.propsTransformation.push(tagEnd);
            this.propsTransformation.push([tagEnd, tagEnd + 1]);
            // Overwrite necessary or else we get really weird mappings
            this.str.overwrite(tagEnd, tagEnd + 1, '', { contentOnly: true });
        }
        if (this.node.name === 'svelte:self') {
            // TODO try to get better typing here, maybe TS allows us to use the created class
            // even if it's used in the function that is used to create it
            this._name = '$$_svelteself' + this.computeDepth();
            this.startTransformation.push('{ __sveltets_2_createComponentAny({');
            this.addNameConstDeclaration = () => (this.startTransformation[0] = `{ const ${this._name} = __sveltets_2_createComponentAny({`);
            this.startEndTransformation.push('});');
        }
        else {
            const isSvelteComponentTag = this.node.name === 'svelte:component';
            // We don't know if the thing we use to create the Svelte component with
            // is actually a proper Svelte component, which would lead to errors
            // when accessing things like $$prop_def. Therefore widen the type
            // here, falling back to a any-typed component to ensure the user doesn't
            // get weird followup-errors all over the place. The diagnostic error
            // will be on the __sveltets_2_ensureComponent part, giving a more helpful message
            // The name is reversed here so that when the component is undeclared,
            // TypeScript won't suggest the undeclared variable to be a misspelling of the generated variable
            this._name =
                '$$_' +
                    Array.from(sanitizePropName(this.node.name)).reverse().join('') +
                    this.computeDepth();
            const constructorName = this._name + 'C';
            const nodeNameStart = isSvelteComponentTag
                ? this.node.expression.start
                : this.str.original.indexOf(this.node.name, this.node.start);
            const nodeNameEnd = isSvelteComponentTag
                ? this.node.expression.end
                : nodeNameStart + this.node.name.length;
            // Errors about the props as a whole (missing props) are reported at `props`,
            // place them at the tag name
            const props = mapGenerated(spanMapGenerator, 'props', [
                this.startTagStart + 1,
                this.tagNameEnd
            ]);
            this.startTransformation.push(`{ const ${constructorName} = __sveltets_2_ensureComponent(`, [nodeNameStart, nodeNameEnd], `); new ${constructorName}({ target: __sveltets_2_any(), ${props}: {`);
            spanMapGenerator === null || spanMapGenerator === void 0 ? void 0 : spanMapGenerator.addSourceSpan(nodeNameStart, nodeNameEnd, {
                features: componentNameFlags
            });
            this.addNameConstDeclaration = () => {
                this.startTransformation[2] = `); const ${this._name} = new ${constructorName}({ target: __sveltets_2_any(), ${props}: {`;
            };
            this.startEndTransformation.push('}});');
        }
    }
    /**
     * prop={foo}  -->  "prop": foo,
     * @param name Property name
     * @param value Attribute value, if present. If not present, this is treated as a shorthand attribute
     */
    addProp(name, value) {
        if (value) {
            this.propsTransformation.push(...name, ':', ...value, ',');
        }
        else {
            this.propsTransformation.push(...name, ',');
        }
    }
    /**
     * on:click={xxx}  -->  $$_Component.$on("click", xxx)
     * @param name Event name
     * @param expression Event handler, if present
     */
    addEvent([nameStart, nameEnd], expression, leadingComments = [], trailingComments = [], openingQuote = '"') {
        this.eventsTransformation.push(...leadingComments, `${this.name}.$on(`, surroundWith(this.str, [nameStart, nameEnd], openingQuote, '"'), ', ', expression ? expression : '() => {}', ');', ...trailingComments);
    }
    /**
     * Handle the slot of `<... slot=".." />`
     * @param transformation Slot name transformation
     */
    addSlotName(transformation) {
        this.slotLetsTransformation = this.slotLetsTransformation || [[], []];
        this.slotLetsTransformation[0] = transformation;
    }
    /**
     * Handle the let: of `<... let:xx={yy} />`
     * @param transformation Let transformation
     */
    addSlotLet(transformation) {
        this.slotLetsTransformation = this.slotLetsTransformation || [['default'], []];
        this.slotLetsTransformation[1].push(...transformation, ',');
    }
    addImplicitSnippetProp(name, transforms) {
        this.addProp([name], transforms);
        this.snippetPropsTransformation.push(this.str.original.slice(name[0], name[1]));
    }
    /**
     * Add something right after the start tag end.
     */
    appendToStartEnd(value) {
        this.startEndTransformation.push(...value);
    }
    performTransformation() {
        var _a, _b, _c;
        const namedSlotLetTransformation = [];
        const defaultSlotLetTransformation = [];
        if (this.slotLetsTransformation) {
            const dummyParameter = this.spanMapGenerator ? '' : '$$_$$';
            const dummyDestructuringParameter = this.spanMapGenerator
                ? ''
                : surroundWithIgnoreComments(dummyParameter) + ',';
            if (this.slotLetsTransformation[0][0] === 'default') {
                defaultSlotLetTransformation.push(
                // add dummy destructuring parameter because if all parameters are unused,
                // the mapping will be confusing, because TS will highlight the whole destructuring
                `{const {${dummyDestructuringParameter}`, ...this.slotLetsTransformation[1], `} = ${this.name}.$$slot_def.default;${dummyParameter};`);
            }
            else {
                namedSlotLetTransformation.push(
                // See comment above
                `{const {${dummyDestructuringParameter}`, ...this.slotLetsTransformation[1], `} = ${this.parent.name}.$$slot_def["`, ...this.slotLetsTransformation[0], '"];' + dummyParameter + ';');
            }
            this.endTransformation.push('}');
        }
        const snippetPropVariables = (_a = this.snippetPropsTransformation) === null || _a === void 0 ? void 0 : _a.join(', ');
        const snippetPropVariablesDeclaration = snippetPropVariables
            ? surroundWithIgnoreComments(`const {${snippetPropVariables}} = ${this.name}.$$prop_def;`)
            : '';
        if (this.isSelfclosing) {
            const whitespaceProps = mapStartTagWhitespace(this.str, this.tagNameEnd, this.startTagEnd, true, this.node.attributes, this.spanMapGenerator, (_b = this.node.expression) === null || _b === void 0 ? void 0 : _b.end);
            this.endTransformation.push('}');
            transform(this.str, this.startTagStart, this.startTagEnd, [
                // Named slot transformations go first inside a outer block scope because
                // <Comp let:xx {x} /> means "use the x of let:x", and without a separate
                // block scope this would give a "used before defined" error
                ...namedSlotLetTransformation,
                ...this.startTransformation,
                ...this.propsTransformation,
                ...whitespaceProps,
                ...this.startEndTransformation,
                ...this.eventsTransformation,
                ...defaultSlotLetTransformation,
                snippetPropVariablesDeclaration,
                ...this.endTransformation
            ], this.spanMapGenerator);
        }
        else {
            let endStart = this.str.original
                .substring(this.node.start, this.node.end)
                .lastIndexOf(`</${this.node.name}`);
            if (endStart === -1) {
                // Can happen in loose parsing mode when there's no closing tag
                endStart = this.node.end;
                this.startTagEnd = Math.max(this.node.end - 1, this.tagNameEnd);
            }
            else {
                endStart += this.node.start;
            }
            if (!this.node.name.startsWith('svelte:') && endStart !== this.node.end) {
                // Ensure the end tag is mapped, too. </Component> -> Component}
                this.endTransformation.push([endStart + 2, endStart + this.node.name.length + 2]);
            }
            this.endTransformation.push('}');
            let transformationEnd = this.startTagEnd;
            let whitespaceEnd = endStart === this.node.end ? this.node.end : this.startTagEnd;
            if (endStart === this.node.end && this.str.original[whitespaceEnd - 1] !== '>') {
                while (whitespaceEnd < this.str.original.length &&
                    /[ \t]/.test(this.str.original[whitespaceEnd])) {
                    whitespaceEnd++;
                }
            }
            const whitespaceProps = mapStartTagWhitespace(this.str, this.tagNameEnd, whitespaceEnd, false, this.node.attributes, this.spanMapGenerator, (_c = this.node.expression) === null || _c === void 0 ? void 0 : _c.end);
            // The transformation is the whole start tag + <, ex: <Comp
            // To avoid the "cannot move inside itself" error,
            // manually remove the first character and let the transform function skip removing unused
            if (transformationEnd === this.tagNameEnd) {
                transformationEnd = this.startTagStart;
                this.str.remove(this.startTagStart, this.startTagStart + 1);
            }
            transform(this.str, this.startTagStart, transformationEnd, [
                // See comment above why this goes first
                ...namedSlotLetTransformation,
                ...this.startTransformation,
                ...this.propsTransformation,
                ...whitespaceProps,
                ...this.startEndTransformation,
                ...this.eventsTransformation,
                snippetPropVariablesDeclaration,
                ...defaultSlotLetTransformation
            ], this.spanMapGenerator);
            transform(this.str, endStart, this.node.end, this.endTransformation, this.spanMapGenerator);
        }
    }
    computeStartTagEnd() {
        var _a;
        if ((_a = this.node.children) === null || _a === void 0 ? void 0 : _a.length) {
            return this.node.children[0].start;
        }
        return this.isSelfclosing
            ? this.node.end
            : this.str.original.lastIndexOf('>', this.node.end - 2) + 1;
    }
    computeIsSelfclosing() {
        return this.str.original[this.node.end - 2] === '/';
    }
    computeDepth() {
        let idx = 0;
        let parent = this.parent;
        while (parent) {
            parent = parent.parent;
            idx++;
        }
        return idx;
    }
}

/**
 * List taken from `elements.d.ts` in Svelte core by searching for all attributes of type `number | undefined | null`;
 */
const numberOnlyAttributes = new Set([
    'aria-colcount',
    'aria-colindex',
    'aria-colspan',
    'aria-level',
    'aria-posinset',
    'aria-rowcount',
    'aria-rowindex',
    'aria-rowspan',
    'aria-setsize',
    'aria-valuemax',
    'aria-valuemin',
    'aria-valuenow',
    'results',
    'span',
    'marginheight',
    'marginwidth',
    'maxlength',
    'minlength',
    'currenttime',
    'defaultplaybackrate',
    'volume',
    'high',
    'low',
    'optimum',
    'start',
    'size',
    'border',
    'cols',
    'rows',
    'colspan',
    'rowspan',
    'tabindex'
]);
/**
 * Handle various kinds of attributes and make them conform to being valid in context of a object definition
 * - {x}   --->    x
 * - x="{..}"   --->    x:..
 * - lowercase DOM attributes
 * - multi-value handling
 */
function handleAttribute(str, attr, parent, preserveCase, svelte5Plus, element, spanMapGenerator) {
    if (parent.name === '!DOCTYPE' ||
        ['Style', 'Script'].includes(parent.type) ||
        (attr.name === 'name' && parent.type === 'Slot')) {
        // - <!DOCTYPE html> is already removed by now from MagicString
        // - Don't handle script / style tag attributes (context or lang for example)
        // - name=".." of <slot> tag is already handled in Element
        return;
    }
    if (attr.name === 'slot' &&
        attributeValueIsOfType(attr.value, 'Text') &&
        element.parent instanceof InlineComponent) {
        // - slot=".." in context of slots with let:xx is handled differently
        element.addSlotName([[attr.value[0].start, attr.value[0].end]]);
        return;
    }
    const addAttribute = element instanceof Element
        ? (name, value) => {
            if (attr.name.startsWith('data-') && !attr.name.startsWith('data-sveltekit-')) {
                // any attribute prefixed with data- is valid, but we can't
                // type that statically, so we need this workaround
                name.unshift('...__sveltets_2_empty({');
                if (!value) {
                    value = ['__sveltets_2_any()'];
                }
                value.push('})');
                element.addAttribute(name, value);
                return;
            }
            const key = parent.type === 'Element' ? transformAttributeCase(attr.name) : attr.name;
            element.addAttribute(name, value, key);
        }
        : (name, value) => {
            if (attr.name.startsWith('--')) {
                // CSS custom properties are not part of the props
                // definition, so wrap them to not get "--xx is invalid prop" errors
                name.unshift('...__sveltets_2_cssProp({');
                if (!value) {
                    value = ['""'];
                }
                value.push('})');
            }
            element.addProp(name, value);
        };
    /**
     * lowercase the attribute name to make it adhere to our intrinsic elements definition
     */
    const transformAttributeCase = (name) => {
        if (!preserveCase &&
            !svgAttributes.find((x) => x == name) &&
            !(element instanceof Element && element.isCustomElement()) &&
            !(svelte5Plus && name.startsWith('on'))) {
            return name.toLowerCase();
        }
        else {
            return name;
        }
    };
    // Handle attribute name
    const attributeName = getLeadingCommentTransformation(attr);
    const trailingComments = getTrailingCommentTransformation(attr);
    if (attributeValueIsOfType(attr.value, 'AttributeShorthand')) {
        // For the attribute shorthand, the name will be the mapped part
        let [start, end] = [attr.value[0].start, attr.value[0].end];
        if (start === end) {
            // Loose parsing mode, we have an empty attribute value, e.g. {}
            // For proper intellisense we need to make this a non-empty expression.
            start--;
            str.overwrite(start, end, ' ', { contentOnly: true });
        }
        spanMapGenerator === null || spanMapGenerator === void 0 ? void 0 : spanMapGenerator.addSourceSpan(attr.start, attr.end);
        addAttribute([[start, end], ...trailingComments]);
        return;
    }
    else {
        let name = element instanceof Element && parent.type === 'Element'
            ? transformAttributeCase(attr.name)
            : attr.name;
        // surround with quotes because dashes or other invalid property characters could be part of the name
        // Overwrite first char with "+char because TS will squiggle the whole "prop" including quotes when something is wrong
        if (name !== attr.name) {
            name = '"' + name;
            str.overwrite(attr.start, attr.start + attr.name.length, name);
        }
        else {
            str.overwrite(attr.start, attr.start + 1, '"' + str.original.charAt(attr.start), {
                contentOnly: true
            });
        }
        spanMapGenerator === null || spanMapGenerator === void 0 ? void 0 : spanMapGenerator.addSourceSpan(attr.start, attr.start + attr.name.length);
        attributeName.push([attr.start, attr.start + attr.name.length], '"');
    }
    // Handle attribute value
    const attributeValue = [];
    if (attr.value === true) {
        attributeValue.push(attr.name === 'popover' ? '""' : 'true', ...trailingComments);
        addAttribute(attributeName, attributeValue);
        return;
    }
    if (attr.value.length == 0) {
        // shouldn't happen
        addAttribute(attributeName, ['""', ...trailingComments]);
        return;
    }
    //handle single value
    if (attr.value.length == 1) {
        const attrVal = attr.value[0];
        if (attrVal.type == 'Text') {
            // Handle the attr="" special case with a transformation that allows mapping of the position
            if (attrVal.start === attrVal.end) {
                addAttribute(attributeName, [[attrVal.start - 1, attrVal.end + 1]]);
                return;
            }
            const lastCharIndex = attrVal.end - 1;
            const hasBrackets = str.original[lastCharIndex] === '}' ||
                ((str.original[lastCharIndex] === '"' || str.original[lastCharIndex] === "'") &&
                    str.original[lastCharIndex - 1] === '}');
            const needsNumberConversion = !hasBrackets &&
                parent.type === 'Element' &&
                numberOnlyAttributes.has(attr.name.toLowerCase()) &&
                !isNaN(attrVal.data);
            const includesTemplateLiteralQuote = attrVal.data.includes('`');
            const quote = !includesTemplateLiteralQuote
                ? '`'
                : ['"', "'"].includes(str.original[attrVal.start - 1])
                    ? str.original[attrVal.start - 1]
                    : '"';
            if (!needsNumberConversion) {
                attributeValue.push(quote);
            }
            const escapedValue = tryEscapeAttributeValue(attrVal.data, !includesTemplateLiteralQuote);
            if (escapedValue !== null) {
                str.overwrite(attrVal.start, attrVal.end, escapedValue, { contentOnly: true });
            }
            spanMapGenerator === null || spanMapGenerator === void 0 ? void 0 : spanMapGenerator.addSourceSpan(attrVal.start, attrVal.end);
            attributeValue.push([attrVal.start, attrVal.end]);
            if (!needsNumberConversion) {
                attributeValue.push(quote);
            }
            attributeValue.push(...trailingComments);
            addAttribute(attributeName, attributeValue);
        }
        else if (attrVal.type == 'MustacheTag') {
            let [start, end] = rangeWithTrailingPropertyAccess(str.original, attrVal.expression);
            if (start === end) {
                // Loose parsing mode, we have an empty attribute value, e.g. attr={}
                // For proper intellisense we need to make this a non-empty expression.
                start--;
                str.overwrite(start, end, ' ', { contentOnly: true });
            }
            attributeValue.push([start, end], ...trailingComments);
            addAttribute(attributeName, attributeValue);
        }
        return;
    }
    // We have multiple attribute values, so we build a template string out of them.
    for (const n of attr.value) {
        if (n.type === 'MustacheTag') {
            str.appendRight(n.start, '$');
        }
    }
    attributeValue.push('`', [attr.value[0].start, attr.value[attr.value.length - 1].end], '`', ...trailingComments);
    addAttribute(attributeName, attributeValue);
}
function attributeValueIsOfType(value, type) {
    return value !== true && value.length == 1 && value[0].type == type;
}
function tryEscapeAttributeValue(str, useTemplateLiteral) {
    // Multiline attribute value text which can't be wrapped in a template literal
    // -> ensure it's still a valid transformation by transforming the actual line break
    // \ is not a valid escape in HTML, but it could be part of the attribute value and would break the generated code
    if (!str.includes('\\') && (useTemplateLiteral || !str.includes('\n'))) {
        return null;
    }
    return JSON.stringify(str).slice(1, -1);
}

/**
 * This needs to be called on the way out, not on the way on, when walking,
 * because else the order of moves might get messed up with moves in
 * the children.
 *
 * The await block consists of these blocks:
 *- expression: the promise - has start and end
 *- value: the result of the promise - has start and end
 *- error: the error branch value - has start and end
 *- pending: start/end of the pending block (if exists), with skip boolean
 *- then: start/end of the then block (if exists), with skip boolean
 *- catch: start/end of the catch block (if exists), with skip boolean
 *
 * Implementation note:
 * As soon there's a `then` with a value, we transform that to
 * `{const $$_value = foo; {const foo = await $$_value;..}}` because
 *
 * - `{#await foo then foo}` or `{#await foo}..{:then foo}..` is valid Svelte code
 * - `{#await foo} {bar} {:then bar} {bar} {/await} is valid Svelte code`
 *
 *  Both would throw "variable used before declaration" if we didn't do the
 * transformation this way.
 */
function handleAwait(str, awaitBlock, spanMapGenerator) {
    var _a, _b, _c, _d, _e, _f, _g, _h;
    const transforms = ['{ '];
    if (!awaitBlock.pending.skip) {
        transforms.push([awaitBlock.pending.start, awaitBlock.pending.end]);
    }
    if (awaitBlock.error || !awaitBlock.catch.skip) {
        transforms.push('try { ');
    }
    if (awaitBlock.value) {
        transforms.push('const $$_value = ');
    }
    const expressionEnd = withTrailingPropertyAccess(str.original, awaitBlock.expression.end);
    transforms.push('await (', [awaitBlock.expression.start, expressionEnd], ');');
    if (awaitBlock.value) {
        const end = (_b = (_a = awaitBlock.value.typeAnnotation) === null || _a === void 0 ? void 0 : _a.end) !== null && _b !== void 0 ? _b : awaitBlock.value.end;
        transforms.push('{ const ', [awaitBlock.value.start, end], ' = $$_value; ');
    }
    if (!awaitBlock.then.skip) {
        if (awaitBlock.pending.skip) {
            transforms.push([awaitBlock.then.start, awaitBlock.then.end]);
        }
        else if ((_c = awaitBlock.then.children) === null || _c === void 0 ? void 0 : _c.length) {
            transforms.push([
                awaitBlock.then.children[0].start,
                awaitBlock.then.children[awaitBlock.then.children.length - 1].end
            ]);
        }
    }
    if (awaitBlock.value) {
        transforms.push('}');
    }
    if (awaitBlock.error || !awaitBlock.catch.skip) {
        transforms.push('} catch($$_e) { ');
        const end = (_f = (_e = (_d = awaitBlock.error) === null || _d === void 0 ? void 0 : _d.typeAnnotation) === null || _e === void 0 ? void 0 : _e.end) !== null && _f !== void 0 ? _f : (_g = awaitBlock.error) === null || _g === void 0 ? void 0 : _g.end;
        if (awaitBlock.error) {
            transforms.push('const ', [awaitBlock.error.start, end], ' = __sveltets_2_any();');
        }
        if (!awaitBlock.catch.skip && ((_h = awaitBlock.catch.children) === null || _h === void 0 ? void 0 : _h.length)) {
            transforms.push([
                awaitBlock.catch.children[0].start,
                awaitBlock.catch.children[awaitBlock.catch.children.length - 1].end
            ]);
        }
        transforms.push('}');
    }
    transforms.push('}');
    transform(str, awaitBlock.start, awaitBlock.end, transforms, spanMapGenerator);
}

/**
 * List of binding names that are transformed to sth like `binding = variable`.
 */
const oneWayBindingAttributes = new Set([
    'clientWidth',
    'clientHeight',
    'offsetWidth',
    'offsetHeight',
    'duration',
    'seeking',
    'ended',
    'readyState',
    'naturalWidth',
    'naturalHeight'
]);
/**
 * List of binding names that are transformed to sth like `binding = variable as GeneratedCode`.
 */
const oneWayBindingAttributesNotOnElement = new Map([
    ['contentRect', 'DOMRectReadOnly'],
    ['contentBoxSize', 'ResizeObserverSize[]'],
    ['borderBoxSize', 'ResizeObserverSize[]'],
    ['devicePixelContentBoxSize', 'ResizeObserverSize[]'],
    // available on the element, but with a different type
    ['buffered', "import('svelte/elements').SvelteMediaTimeRange[]"],
    ['played', "import('svelte/elements').SvelteMediaTimeRange[]"],
    ['seekable', "import('svelte/elements').SvelteMediaTimeRange[]"]
]);
const supportsBindThis = [
    'InlineComponent',
    'Element',
    'Body',
    'Slot' // only valid for Web Components compile target
];
/**
 * Transform bind:xxx into something that conforms to JS/TS
 */
function handleBinding(str, attr, parent, element, preserveBind, isSvelte5Plus, emitJsDoc, isTsFile, spanMapGenerator) {
    const isGetSetBinding = attr.expression.type === 'SequenceExpression';
    const [get, set] = isGetSetBinding ? attr.expression.expressions : [];
    const leadingComments = getLeadingCommentTransformation(attr);
    const trailingComments = getTrailingCommentTransformation(attr);
    // bind this
    if (attr.name === 'this' && supportsBindThis.includes(parent.type)) {
        // bind:this is effectively only works bottom up - the variable is updated by the element, not
        // the other way round. So we check if the instance is assignable to the variable.
        // Note: If the component unmounts (it's inside an if block, or svelte:component this={null},
        // the value becomes null, but we don't add it to the clause because it would introduce
        // worse DX for the 99% use case, and because null !== undefined which others might use to type the declaration.
        if (isGetSetBinding) {
            element.appendToStartEnd([
                ...leadingComments,
                '(',
                [set.start, set.end],
                `)(${element.name});`,
                ...trailingComments
            ]);
        }
        else {
            appendOneWayBinding(attr, ` = ${element.name}`, element, leadingComments, trailingComments);
        }
        return;
    }
    if (!isGetSetBinding) {
        // bind group on input
        if (element instanceof Element && attr.name == 'group' && parent.name == 'input') {
            // add reassignment to force TS to widen the type of the declaration (in case it's never reassigned anywhere else)
            appendOneWayBinding(attr, ' = __sveltets_2_any(null)', element, leadingComments, trailingComments);
            return;
        }
        // one way binding
        if (oneWayBindingAttributes.has(attr.name) && element instanceof Element) {
            appendOneWayBinding(attr, `= ${element.name}.${attr.name}`, element, leadingComments, trailingComments);
            return;
        }
        // one way binding whose property is not on the element
        if (oneWayBindingAttributesNotOnElement.has(attr.name) && element instanceof Element) {
            const useTypescriptSyntax = isTsFile || !emitJsDoc;
            const bindingType = oneWayBindingAttributesNotOnElement.get(attr.name);
            const bindingValue = useTypescriptSyntax
                ? `null as ${bindingType}`
                : `/** @type {${bindingType}} */ (null)`;
            const unwrapped = unwrapTypescriptNode(attr.expression);
            element.appendToStartEnd([
                ...leadingComments,
                [unwrapped.start, getEnd(unwrapped)],
                `= ${surroundWithIgnoreComments(bindingValue)};`,
                ...trailingComments
            ]);
            return;
        }
        // add reassignment to force TS to widen the type of the declaration (in case it's never reassigned anywhere else)
        const unwrapped = unwrapTypescriptNode(attr.expression);
        const expressionStr = str.original.substring(unwrapped.start, getEnd(unwrapped));
        element.appendToStartEnd([
            surroundWithIgnoreComments(`() => ${expressionStr} = __sveltets_2_any(null);`)
        ]);
    }
    // other bindings which are transformed to normal attributes/props
    const isShorthand = attr.expression.start === attr.start + 'bind:'.length;
    let name;
    if (preserveBind && element instanceof Element) {
        // HTML typings - preserve the bind: prefix
        if (isShorthand) {
            const withQuote = mapGenerated(spanMapGenerator, `"${str.original.substring(attr.start, attr.end)}"`, [attr.start, attr.end]);
            name = [...leadingComments, withQuote];
        }
        else {
            const endIndex = str.original.lastIndexOf('=', attr.expression.start);
            name = [...leadingComments, [attr.start, endIndex], '"'];
            str.overwrite(attr.start, attr.start + 1, '"' + str.original.charAt(attr.start), {
                contentOnly: true
            });
            spanMapGenerator === null || spanMapGenerator === void 0 ? void 0 : spanMapGenerator.addSourceSpan(attr.start, endIndex);
        }
    }
    else {
        // Other typings - remove the bind: prefix
        name = isShorthand
            ? [...leadingComments, [attr.expression.start, attr.expression.end]]
            : [
                ...leadingComments,
                [
                    attr.start + 'bind:'.length,
                    str.original.lastIndexOf('=', attr.expression.start)
                ]
            ];
    }
    const value = isShorthand
        ? preserveBind && element instanceof Element
            ? [rangeWithTrailingPropertyAccess(str.original, attr.expression), ...trailingComments]
            : undefined
        : isGetSetBinding
            ? [
                '__sveltets_2_get_set_binding(',
                [get.start, get.end],
                ',',
                rangeWithTrailingPropertyAccess(str.original, set),
                ')',
                ...trailingComments
            ]
            : [rangeWithTrailingPropertyAccess(str.original, attr.expression), ...trailingComments];
    if (!value) {
        name.push(...trailingComments);
    }
    if (isSvelte5Plus && element instanceof InlineComponent) {
        // To check if property is actually bindable
        // Content mapper mode: the access is mapped to the `bind:` directive (diagnostics only), so
        // the error for a prop that isn't bindable is reported there, also by plain `tsc`
        const bindings = mapGenerated(spanMapGenerator, `${element.name}.$$bindings`, [
            attr.start,
            attr.end
        ]);
        element.appendToStartEnd([`${bindings} = '${attr.name}';`]);
    }
    if (element instanceof Element) {
        element.addAttribute(name, value);
    }
    else {
        element.addProp(name, value);
    }
}
function appendOneWayBinding(attr, assignment, element, leadingComments, trailingComments) {
    const expression = attr.expression;
    const unwrapped = unwrapTypescriptNode(expression);
    const end = getEnd(unwrapped);
    const hasTypeAnnotation = expression.typeAnnotation || isTypescriptNode(expression);
    const array = [...leadingComments, [unwrapped.start, end]];
    if (hasTypeAnnotation && unwrapped.start > expression.start) {
        const match = assignment.match(/^(\s*=\s*)(.*)$/);
        if (match) {
            array.push(match[1], [expression.start, unwrapped.start], match[2]);
        }
        else {
            array.push(assignment);
        }
    }
    else {
        array.push(assignment + (hasTypeAnnotation ? '' : ';'));
    }
    array.push(...trailingComments);
    if (hasTypeAnnotation) {
        array.push([end, expression.end], ';');
    }
    element.appendToStartEnd(array);
}

/**
 * class:xx={yyy}   --->   yyy;
 */
function handleClassDirective(str, attr, element) {
    element.appendToStartEnd([rangeWithTrailingPropertyAccess(str.original, attr.expression), ';']);
}

/**
 * `{@const x = y}` --> `const x = y;`
 *
 * The transformation happens directly in-place. This is more strict than the
 * Svelte compiler because the compiler moves all const declarations to the top.
 * This transformation results in `x used before being defined` errors if someone
 * uses a const variable before declaring it, which arguably is more helpful
 * than what the Svelte compiler does.
 */
function handleConstTag(str, constTag) {
    str.overwrite(constTag.start, constTag.expression.start, 'const ');
    str.overwrite(withTrailingPropertyAccess(str.original, constTag.expression.end), constTag.end, ';');
}

/**
 * `{let x = y}` --> `let x = y;`
 */
function handleDeclarationTag(str, declarationTag) {
    str.remove(declarationTag.start, declarationTag.declaration.start);
    str.overwrite(declarationTag.declaration.end, declarationTag.end, ';');
}

/**
 * {@debug a}		--->   ;a;
 * {@debug a, b}	--->   ;a;b;
 */
function handleDebug(str, debugBlock) {
    let cursor = debugBlock.start;
    for (const identifier of debugBlock.identifiers) {
        str.overwrite(cursor, identifier.start, ';', { contentOnly: true });
        cursor = identifier.end;
    }
    str.overwrite(cursor, debugBlock.end, ';', { contentOnly: true });
}

/**
 * Transform #each into a for-of loop
 *
 * Implementation notes:
 * - If code is
 *   `{#each items as items,i (key)}`
 *   then the transformation is
 *   `{ const $$_each = __sveltets_2_ensureArray(items); for (const items of $$_each) { let i = 0;key;`.
 *   Transform it this way because `{#each items as items}` is valid Svelte code, but the transformation
 *   `for(const items of items){..}` is invalid ("variable used before declaration"). Don't do the transformation
 *   like this every time because `$$_each` could turn up in the autocomplete.
 *
 * - The `ensureArray` method checks that only `ArrayLike` objects are passed to `#each`.
 *   `for (const ..)` wouldn't error in this case because it accepts any kind of iterable.
 *
 * - `{#each true, items as item}` is valid, we need to add braces around that expression, else
 *   `ensureArray` will error that there are more args than expected
 */
function handleEach(str, eachBlock, spanMapGenerator) {
    var _a, _b, _c, _d, _e, _f, _g;
    const contextEndWithType = (_c = (_b = (_a = eachBlock.context) === null || _a === void 0 ? void 0 : _a.typeAnnotation) === null || _b === void 0 ? void 0 : _b.end) !== null && _c !== void 0 ? _c : (_d = eachBlock.context) === null || _d === void 0 ? void 0 : _d.end;
    const startEnd = str.original.indexOf('}', (_g = (_f = (_e = eachBlock.key) === null || _e === void 0 ? void 0 : _e.end) !== null && _f !== void 0 ? _f : contextEndWithType) !== null && _g !== void 0 ? _g : eachBlock.expression.end) + 1;
    let transforms;
    // {#each true, [1,2]} is valid but for (const x of true, [1,2]) is not if not wrapped with braces
    const containsComma = str.original
        .substring(eachBlock.expression.start, eachBlock.expression.end)
        .includes(',');
    const expressionEnd = getEnd(eachBlock.expression);
    const contextEnd = eachBlock.context && getEnd(eachBlock.context);
    const arrayAndItemVarTheSame = !!eachBlock.context &&
        str.original.substring(eachBlock.expression.start, expressionEnd) ===
            str.original.substring(eachBlock.context.start, contextEnd);
    if (arrayAndItemVarTheSame) {
        transforms = [
            `{ const $$_each = __sveltets_2_ensureArray(${containsComma ? '(' : ''}`,
            [eachBlock.expression.start, eachBlock.expression.end],
            `${containsComma ? ')' : ''}); for(let `,
            [eachBlock.context.start, contextEnd],
            ' of $$_each){'
        ];
    }
    else {
        transforms = [
            'for(let ',
            eachBlock.context ? [eachBlock.context.start, contextEnd] : '$$each_item',
            ` of __sveltets_2_ensureArray(${containsComma ? '(' : ''}`,
            [eachBlock.expression.start, eachBlock.expression.end],
            `${containsComma ? ')' : ''})){${eachBlock.context ? '' : '$$each_item;'}`
        ];
    }
    if (eachBlock.index) {
        const indexStart = str.original.indexOf(eachBlock.index, contextEndWithType !== null && contextEndWithType !== void 0 ? contextEndWithType : eachBlock.expression.end);
        const indexEnd = indexStart + eachBlock.index.length;
        transforms.push('let ', [indexStart, indexEnd], ' = 1;');
    }
    if (eachBlock.key) {
        transforms.push([eachBlock.key.start, eachBlock.key.end], ';');
    }
    transform(str, eachBlock.start, startEnd, transforms, spanMapGenerator);
    const endEach = str.original.lastIndexOf('{', eachBlock.end - 1);
    // {/each} -> } or {:else} -> }
    if (eachBlock.else) {
        const elseEnd = str.original.lastIndexOf('}', eachBlock.else.start);
        const elseStart = str.original.lastIndexOf('{', elseEnd);
        str.overwrite(elseStart, elseEnd + 1, '}' + (arrayAndItemVarTheSame ? '}' : ''), {
            contentOnly: true
        });
        if (!isImplicitlyClosedBlock(endEach, eachBlock)) {
            str.remove(endEach, eachBlock.end);
        }
    }
    else {
        const closing = '}' + (arrayAndItemVarTheSame ? '}' : '');
        if (isImplicitlyClosedBlock(endEach, eachBlock)) {
            str.prependLeft(eachBlock.end, closing);
        }
        else {
            str.overwrite(endEach, eachBlock.end, closing, {
                contentOnly: true
            });
        }
    }
}

const eventNameFeatures = SpanMapFeature.Definition |
    SpanMapFeature.Hover |
    SpanMapFeature.References |
    SpanMapFeature.Completion;
const componentNameFeatures = eventNameFeatures | SpanMapFeature.Rename;
/**
 * Transform on:xxx={yyy}
 * - For DOM elements: ---> onxxx: yyy,
 * - For Svelte components/special elements: ---> componentInstance.$on("xxx", yyy)}
 */
function handleEventHandler(str, attr, element, spanMapGenerator) {
    const nameStart = str.original.indexOf(':', attr.start) + 1;
    // If there's no expression, it's event bubbling (on:click)
    const nameEnd = nameStart + attr.name.length;
    const leadingComments = getLeadingCommentTransformation(attr);
    const trailingComments = getTrailingCommentTransformation(attr);
    spanMapGenerator === null || spanMapGenerator === void 0 ? void 0 : spanMapGenerator.addSourceSpan(nameStart, nameEnd);
    // the generated prefix of the name maps to its start
    const prefix = (text) => mapGenerated(spanMapGenerator, text, [nameStart, nameStart], element instanceof InlineComponent ? componentNameFeatures : eventNameFeatures);
    if (element instanceof Element) {
        // Prefix with "on:" for better mapping.
        // Surround with quotes because event name could contain invalid prop chars.
        surroundWith(str, [nameStart, nameEnd], prefix('"on:'), '"');
        element.addAttribute([...leadingComments, [nameStart, nameEnd]], attr.expression
            ? [
                rangeWithTrailingPropertyAccess(str.original, attr.expression),
                ...trailingComments
            ]
            : ['undefined', ...trailingComments], `on:${attr.name}`);
    }
    else {
        element.addEvent([nameStart, nameEnd], attr.expression
            ? rangeWithTrailingPropertyAccess(str.original, attr.expression)
            : undefined, leadingComments, trailingComments, prefix('"'));
    }
}

/**
 * Transforms #if and :else if to a regular if control block.
 */
function handleIf(str, ifBlock) {
    if (ifBlock.elseif) {
        // {:else if expr}  -->  } else if(expr) {
        const start = str.original.lastIndexOf('{', ifBlock.expression.start);
        str.overwrite(start, ifBlock.expression.start, '} else if (');
    }
    else {
        // {#if expr}  -->  if (expr){
        str.overwrite(ifBlock.start, ifBlock.expression.start, 'if(');
    }
    const expressionEnd = withTrailingPropertyAccess(str.original, ifBlock.expression.end);
    const end = str.original.indexOf('}', expressionEnd);
    str.overwrite(expressionEnd, end + 1, '){');
    const endif = str.original.lastIndexOf('{', ifBlock.end - 1);
    if (isImplicitlyClosedBlock(endif, ifBlock)) {
        str.prependLeft(ifBlock.end, '}');
    }
    else {
        // {/if} -> }
        str.overwrite(endif, ifBlock.end, '}');
    }
}
/**
 * {:else}   --->   } else {
 */
function handleElse(str, elseBlock, parent) {
    if (parent.type !== 'IfBlock') {
        // This is the else branch of an #each block which is handled elsewhere
        return;
    }
    const elseEnd = str.original.lastIndexOf('}', elseBlock.start);
    const elseword = str.original.lastIndexOf(':else', elseEnd);
    const elseStart = str.original.lastIndexOf('{', elseword);
    str.overwrite(elseStart, elseStart + 1, '}');
    str.overwrite(elseEnd, elseEnd + 1, '{');
    const colon = str.original.indexOf(':', elseword);
    str.remove(colon, colon + 1);
}

/**
 * {#key expr}content{/key}   --->   expr; {content}
 */
function handleKey(str, keyBlock) {
    // {#key expr}   ->   expr;{
    str.overwrite(keyBlock.start, keyBlock.expression.start, '', { contentOnly: true });
    const expressionEnd = withTrailingPropertyAccess(str.original, keyBlock.expression.end);
    const end = str.original.indexOf('}', expressionEnd);
    str.overwrite(expressionEnd, end + 1, '; {');
    // {/key}   -> }
    const endKey = str.original.lastIndexOf('{', keyBlock.end - 1);
    if (!isImplicitlyClosedBlock(endKey, keyBlock)) {
        str.overwrite(endKey, keyBlock.end, '}', { contentOnly: true });
    }
}

/**
 * `let:foo={bar}`  -->  `foo:bar`, which becomes `const {foo:bar} = $$_parent.$$slotDef['slotName'];`
 * @param node
 * @param element
 */
function handleLet(str, node, parent, preserveCase, svelte5Plus, element) {
    if (element instanceof InlineComponent) {
        // let:xx belongs to either the default slot or a named slot,
        // which is determined in Attribute.ts
        addSlotLet(node, element);
    }
    else {
        if (element.parent instanceof InlineComponent) {
            // let:xx is on a HTML element and belongs to a (named slot of a parent component
            addSlotLet(node, element);
        }
        else {
            // let:xx is a regular HTML attribute (probably a mistake by the user)
            handleAttribute(str, {
                start: node.start,
                end: node.end,
                type: 'Attribute',
                name: 'let:' + node.name,
                value: node.expression
                    ? [
                        {
                            type: 'MustacheTag',
                            start: node.expression.start,
                            end: node.expression.end,
                            expression: node.expression
                        }
                    ]
                    : true,
                leadingComments: node.leadingComments,
                trailingComments: node.trailingComments
            }, parent, preserveCase, svelte5Plus, element, undefined);
        }
    }
}
function addSlotLet(node, element) {
    const letTransformation = [
        ...getLeadingCommentTransformation(node),
        [node.start + 'let:'.length, node.start + 'let:'.length + node.name.length]
    ];
    if (node.expression) {
        letTransformation.push(':', [node.expression.start, node.expression.end]);
    }
    letTransformation.push(...getTrailingCommentTransformation(node));
    element.addSlotLet(letTransformation);
}

/**
 * Handle mustache tags that are not part of attributes
 * {a}  -->  a;
 */
function handleMustacheTag(str, node, parent) {
    if (parent.type === 'Attribute' || parent.type === 'StyleDirective') {
        // handled inside Attribute.ts / StyleDirective.ts
        return;
    }
    const text = str.original.slice(node.start + 1, node.end - 1);
    if (text.trimStart().startsWith('{')) {
        // possibly an object literal, wrapping it in parentheses so it's treated as an expression
        str.overwrite(node.start, node.start + 1, ';(', { contentOnly: true });
        str.overwrite(node.end - 1, node.end, ');', { contentOnly: true });
        return;
    }
    str.overwrite(node.start, node.start + 1, '', { contentOnly: true });
    str.overwrite(node.end - 1, node.end, ';', { contentOnly: true });
}

/**
 * {@html ...}   --->   ...;
 */
function handleRawHtml(str, node) {
    str.overwrite(node.start, node.expression.start, ' ');
    str.overwrite(withTrailingPropertyAccess(str.original, node.expression.end), node.end, ';');
}

/**
 * Handle spreaded attributes/props on elements/components by removing the braces.
 * That way they can be added as a regular object spread.
 * `{...xx}` -> `...x`
 */
function handleSpread(node, element) {
    const transformation = [
        ...getLeadingCommentTransformation(node),
        [node.start + 1, node.end - 1],
        ...getTrailingCommentTransformation(node)
    ];
    if (element instanceof Element) {
        element.addAttribute(transformation);
    }
    else {
        element.addProp(transformation);
    }
}

/**
 * style:xx         --->  __sveltets_2_ensureType(String, Number, xx);
 * style:xx={yy}    --->  __sveltets_2_ensureType(String, Number, yy);
 * style:xx="yy"    --->  __sveltets_2_ensureType(String, Number, "yy");
 * style:xx="a{b}"  --->  __sveltets_2_ensureType(String, Number, `a${b}`);
 */
function handleStyleDirective(str, style, element) {
    const htmlx = str.original;
    const ensureType = '__sveltets_2_ensureType(String, Number, ';
    if (style.value === true || style.value.length === 0) {
        element.appendToStartEnd([
            ensureType,
            [htmlx.indexOf(':', style.start) + 1, style.end],
            ');'
        ]);
        return;
    }
    if (style.value.length > 1) {
        // We have multiple attribute values, so we build a template string out of them.
        for (const n of style.value) {
            if (n.type === 'MustacheTag') {
                str.appendRight(n.start, '$');
            }
        }
        element.appendToStartEnd([
            ensureType + '`',
            [style.value[0].start, style.value[style.value.length - 1].end],
            '`);'
        ]);
        return;
    }
    const styleVal = style.value[0];
    if (styleVal.type === 'Text') {
        const quote = ['"', "'"].includes(str.original[styleVal.start - 1])
            ? str.original[styleVal.start - 1]
            : '"';
        element.appendToStartEnd([
            `${ensureType}${quote}`,
            [styleVal.start, styleVal.end],
            `${quote});`
        ]);
    }
    else {
        // MustacheTag
        element.appendToStartEnd([ensureType, [styleVal.start + 1, styleVal.end - 1], ');']);
    }
}

/**
 * Handles a text node transformation.
 * Removes everything except whitespace (for better visual output) when it's normal HTML text for example inside an element
 * to not clutter up the output. For attributes it leaves the text as is.
 */
function handleText(str, node, parent) {
    if (!node.data || parent.type === 'Attribute') {
        return;
    }
    let replacement = node.data.replace(/\S/g, '');
    if (!replacement && node.data.length) {
        // minimum of 1 whitespace which ensure hover or other things don't give weird results
        // where for example you hover over a text and get a hover info about the containing tag.
        replacement = ' ';
    }
    str.overwrite(node.start, node.end, replacement, {
        contentOnly: true
    });
}

/**
 * transition|modifier:xxx(yyy)   --->   __sveltets_2_ensureTransition(xxx(svelte.mapElementTag('..'),(yyy)));
 *
 * In content mapper mode, with the arguments Svelte passes if the function requires a third one:
 * `xxx(..., (yyy), ...__sveltets_2_transitionRest(xxx))` adds `{ direction }`. Otherwise TypeScript
 * reports "Expected 3 arguments" for such functions; TS6 filters that with the checker afterwards.
 * Without params in the template, TypeScript still reports that error.
 */
function handleTransitionDirective(str, attr, element, spanMapGenerator) {
    const trailingComments = getTrailingCommentTransformation(attr);
    const nameRange = getDirectiveNameStartEndIdx(str, attr);
    const mapElement = addDirectiveNameMapping(spanMapGenerator, nameRange, `${element.typingsNamespace}.mapElementTag('${element.tagName}')`);
    const transformations = [
        ...getLeadingCommentTransformation(attr),
        '__sveltets_2_ensureTransition(',
        nameRange,
        `(${mapElement}`
    ];
    if (attr.expression) {
        transformations.push(',(', rangeWithTrailingPropertyAccess(str.original, attr.expression), ')');
    }
    if (spanMapGenerator) {
        // The copy of the name is ignored (an undefined name is reported once, at the name); the
        // arguments are reported at the directive name
        const name = surroundWithIgnoreComments(str.original.slice(nameRange[0], nameRange[1]));
        transformations.push(', ', spanMapGenerator.mapGenerated(`...__sveltets_2_transitionRest(${name})`, nameRange));
    }
    transformations.push('));', ...trailingComments);
    element.appendToStartEnd(transformations);
}

/**
 * Transform #snippet into a function
 *
 * ```html
 * {#snippet foo(bar)}
 * ..
 * {/snippet}
 * ```
 * --> if standalone:
 * ```ts
 * const foo = (bar) => { async () => {
 * ..
 * };return return __sveltets_2_any(0)};
 * ```
 * --> if slot prop:
 * ```ts
 * foo: (bar) => {
 * ..
 * }
 * ```
 */
function handleSnippet(str, snippetBlock, spanMapGenerator, component, emitJsDoc = false, isTsFile = false) {
    var _a, _b, _c, _d, _e, _f, _g, _h, _j, _k;
    const isImplicitProp = component !== undefined;
    const endSnippet = str.original.lastIndexOf('{', snippetBlock.end - 1);
    const usTSSyntax = isTsFile || !emitJsDoc;
    const afterSnippet = isImplicitProp
        ? `};return __sveltets_2_any(0)}`
        : `};return __sveltets_2_any(0)};`;
    if (isImplicitlyClosedBlock(endSnippet, snippetBlock)) {
        str.prependLeft(snippetBlock.end, afterSnippet);
    }
    else {
        str.overwrite(endSnippet, snippetBlock.end, afterSnippet, {
            contentOnly: true
        });
    }
    const lastParameter = (_a = snippetBlock.parameters) === null || _a === void 0 ? void 0 : _a.at(-1);
    const startEnd = str.original.indexOf('}', (_d = (_c = (_b = lastParameter === null || lastParameter === void 0 ? void 0 : lastParameter.typeAnnotation) === null || _b === void 0 ? void 0 : _b.end) !== null && _c !== void 0 ? _c : lastParameter === null || lastParameter === void 0 ? void 0 : lastParameter.end) !== null && _d !== void 0 ? _d : snippetBlock.expression.end) + 1;
    let parameters;
    if ((_e = snippetBlock.parameters) === null || _e === void 0 ? void 0 : _e.length) {
        const firstParameter = snippetBlock.parameters[0];
        const start = (_h = (_g = (_f = firstParameter === null || firstParameter === void 0 ? void 0 : firstParameter.leadingComments) === null || _f === void 0 ? void 0 : _f[0]) === null || _g === void 0 ? void 0 : _g.start) !== null && _h !== void 0 ? _h : firstParameter.start;
        const end = (_k = (_j = lastParameter.typeAnnotation) === null || _j === void 0 ? void 0 : _j.end) !== null && _k !== void 0 ? _k : lastParameter.end;
        parameters = [start, end];
    }
    // inner async function for potential #await blocks
    const afterParameters = ` => { async ()${IGNORE_POSITION_COMMENT} => {`;
    if (isImplicitProp) {
        /** Can happen in loose parsing mode, e.g. code is currently `{#snippet }` */
        const emptyId = snippetBlock.expression.start === snippetBlock.expression.end;
        if (emptyId) {
            // Give intellisense a way to map into the right position for implicit prop completion
            str.overwrite(snippetBlock.start, snippetBlock.expression.start - 1, '', {
                contentOnly: true
            });
            str.overwrite(snippetBlock.expression.start - 1, snippetBlock.expression.start, ' ', {
                contentOnly: true
            });
        }
        else {
            str.overwrite(snippetBlock.start, snippetBlock.expression.start, '', {
                contentOnly: true
            });
        }
        const transforms = ['('];
        if (parameters) {
            transforms.push(parameters);
            const [start, end] = parameters;
            str.overwrite(snippetBlock.expression.end, start, '', {
                contentOnly: true
            });
            str.overwrite(end, startEnd, '', { contentOnly: true });
        }
        else {
            str.overwrite(snippetBlock.expression.end, startEnd, '', { contentOnly: true });
        }
        transforms.push(')' + afterParameters);
        transforms.push([startEnd, snippetBlock.end]);
        if (component instanceof InlineComponent) {
            component.addImplicitSnippetProp([snippetBlock.expression.start - (emptyId ? 1 : 0), snippetBlock.expression.end], transforms);
        }
        else {
            component.addAttribute([[snippetBlock.expression.start - (emptyId ? 1 : 0), snippetBlock.expression.end]], transforms);
        }
    }
    else {
        const transforms = [
            'const ',
            [snippetBlock.expression.start, snippetBlock.expression.end],
            IGNORE_POSITION_COMMENT,
            ` = ${usTSSyntax ? '' : "/** @returns {ReturnType<import('svelte').Snippet>} */ "}${usTSSyntax && snippetBlock.typeParams ? `<${snippetBlock.typeParams}>` : ''}(`
        ];
        if (parameters) {
            transforms.push(parameters);
        }
        transforms.push(')', usTSSyntax
            ? surroundWithIgnoreComments(`: ReturnType<import('svelte').Snippet>`) // shows up nicely preserved on hover, other alternatives don't
            : '', afterParameters);
        transform(str, snippetBlock.start, startEnd, transforms, spanMapGenerator);
    }
}
function handleImplicitChildren(componentNode, component) {
    var _a;
    if (((_a = componentNode.children) === null || _a === void 0 ? void 0 : _a.length) === 0) {
        return;
    }
    let hasSlot = false;
    for (const child of componentNode.children) {
        if (child.type === 'SvelteSelf' ||
            child.type === 'InlineComponent' ||
            child.type === 'Element' ||
            child.type === 'SlotTemplate') {
            if (child.attributes.some((a) => {
                var _a;
                return a.type === 'Attribute' &&
                    a.name === 'slot' &&
                    ((_a = a.value[0]) === null || _a === void 0 ? void 0 : _a.data) !== 'default';
            })) {
                continue;
            }
        }
        if (child.type === 'Comment' ||
            child.type === 'Slot' ||
            (child.type === 'Text' && child.data.trim() === '')) {
            continue;
        }
        if (child.type !== 'SnippetBlock') {
            hasSlot = true;
            break;
        }
    }
    if (!hasSlot) {
        return;
    }
    // it's enough to fake a children prop, we don't need to actually move the content inside (which would also reset control flow)
    component.addProp(['children'], ['() => { return __sveltets_2_any(0); }']);
}
function hoistSnippetBlock(str, blockOrEl) {
    var _a;
    if (blockOrEl.type === 'InlineComponent' || blockOrEl.type === 'SvelteBoundary') {
        // implicit props, handled in InlineComponent
        return;
    }
    let targetPosition;
    for (const node of (_a = blockOrEl.children) !== null && _a !== void 0 ? _a : []) {
        if (node.type !== 'SnippetBlock') {
            if (targetPosition === undefined && (node.type !== 'Text' || node.data.trim() !== '')) {
                targetPosition = node.type === 'Text' ? node.end : node.start;
            }
            continue;
        }
        // already first
        if (targetPosition === undefined) {
            continue;
        }
        if (node.start === targetPosition) {
            continue;
        }
        str.move(node.start, node.end, targetPosition);
    }
}
/**
 * Periscopic's `analyze()` does not treat `<Foo />` template tags as references to `Foo`.
 * Collect those component names so snippet hoisting does not move snippets that use
 * instance-scope components into the module script.
 */
function collectSnippetComponentGlobals(body) {
    const names = new Set();
    for (const root of body !== null && body !== void 0 ? body : []) {
        walk(root, {
            enter(node) {
                var _a;
                if (node.type === 'InlineComponent') {
                    if (node.name === 'svelte:component') {
                        if (((_a = node.expression) === null || _a === void 0 ? void 0 : _a.type) === 'Identifier') {
                            names.add(node.expression.name);
                        }
                    }
                    else if (node.name !== 'svelte:self' &&
                        !node.name.startsWith('svelte:') &&
                        /^([A-Z]|([a-zA-Z]+\.))/.test(node.name)) {
                        names.add(node.name);
                    }
                }
            }
        });
    }
    return [...names];
}

/**
 * `{@render foo(x)}` --> `;foo(x);`
 */
function handleRenderTag(str, renderTag) {
    str.overwrite(renderTag.start, renderTag.expression.start, ';__sveltets_2_ensureSnippet(', {
        contentOnly: true
    });
    str.overwrite(withTrailingPropertyAccess(str.original, renderTag.expression.end), renderTag.end, ');');
}

/**
 * Add this tag to a HTML comment in a Svelte component and its contents will
 * be added as a docstring in the resulting JSX for the component class.
 */
const COMPONENT_DOCUMENTATION_HTML_COMMENT_TAG = '@component';
class ComponentDocumentation {
    constructor() {
        this.componentDocumentation = '';
        this.handleComment = (node) => {
            if ('data' in node &&
                typeof node.data === 'string' &&
                node.data.includes(COMPONENT_DOCUMENTATION_HTML_COMMENT_TAG)) {
                this.componentDocumentation = node.data
                    .replace(COMPONENT_DOCUMENTATION_HTML_COMMENT_TAG, '')
                    .trim();
            }
        };
    }
    getFormatted() {
        if (!this.componentDocumentation) {
            return '';
        }
        if (!this.componentDocumentation.includes('\n')) {
            return `/** ${this.componentDocumentation} */\n`;
        }
        const lines = dedent(this.componentDocumentation)
            .split('\n')
            .map((line) => ` *${line ? ` ${line}` : ''}`)
            .join('\n');
        return `/**\n${lines}\n */\n`;
    }
}

let Scope$1 = class Scope {
    constructor(parent) {
        this.declared = new Set();
        this.parent = parent;
    }
    hasDefined(name) {
        return this.declared.has(name) || (!!this.parent && this.parent.hasDefined(name));
    }
};
class ScopeStack {
    constructor() {
        this.current = new Scope$1();
    }
    push() {
        this.current = new Scope$1(this.current);
    }
    pop() {
        this.current = this.current.parent;
    }
}

function isMember$1(parent, prop) {
    return parent.type == 'MemberExpression' && prop == 'property';
}
function isObjectKey(parent, prop) {
    return parent.type == 'Property' && prop == 'key';
}
function isObjectValue(parent, prop) {
    return parent.type == 'Property' && prop == 'value';
}
function isObjectValueShortHand(property) {
    const { value, key } = property;
    return value && isIdentifier(value) && key.start === value.start && key.end == value.end;
}
function attributeValueIsString(attr) {
    var _a;
    return attr.value.length !== 1 || ((_a = attr.value[0]) === null || _a === void 0 ? void 0 : _a.type) === 'Text';
}
function isDestructuringPatterns(node) {
    return node.type === 'ArrayPattern' || node.type === 'ObjectPattern';
}
function isIdentifier(node) {
    return node.type === 'Identifier';
}
function getSlotName(child) {
    var _a, _b;
    const slot = (_a = child.attributes) === null || _a === void 0 ? void 0 : _a.find((a) => a.name == 'slot');
    return (_b = slot === null || slot === void 0 ? void 0 : slot.value) === null || _b === void 0 ? void 0 : _b[0].raw;
}

const reservedNames = new Set(['$$props', '$$restProps', '$$slots']);
class Stores {
    constructor(scope, isDeclaration) {
        this.scope = scope;
        this.isDeclaration = isDeclaration;
        this.possibleStores = [];
    }
    handleDirective(node, str) {
        if (this.notAStore(node.name) || this.isDeclaration.value) {
            return;
        }
        const start = str.original.indexOf('$', node.start);
        const end = start + node.name.length;
        this.possibleStores.push({
            node: { type: 'Identifier', start, end, name: node.name },
            parent: { start: 0, end: 0, type: '' },
            scope: this.scope.current
        });
    }
    handleIdentifier(node, parent, prop) {
        if (this.notAStore(node.name)) {
            return;
        }
        //handle potential store
        if (this.isDeclaration.value) {
            if (isObjectKey(parent, prop)) {
                return;
            }
            this.scope.current.declared.add(node.name);
        }
        else {
            if (isMember$1(parent, prop) && !parent.computed) {
                return;
            }
            if (isObjectKey(parent, prop)) {
                return;
            }
            this.possibleStores.push({ node, parent, scope: this.scope.current });
        }
    }
    getStoreNames() {
        const stores = this.possibleStores.filter(({ node, scope }) => {
            const name = node.name;
            // if variable starting with '$' was manually declared by the user,
            // this isn't a store access.
            return !scope.hasDefined(name);
        });
        return stores.map(({ node }) => node.name.slice(1));
    }
    notAStore(name) {
        return name[0] !== '$' || reservedNames.has(name);
    }
}

class Scripts {
    constructor(htmlxAst) {
        this.htmlxAst = htmlxAst;
        // All script tags, no matter at what level, are listed within the root children, because
        // of the logic in htmlxparser.ts
        // To get the top level scripts, filter out all those that are part of children's children.
        // Those have another type ('Element' with name 'script').
        this.scriptTags = this.htmlxAst.children.filter((child) => child.type === 'Script');
        this.topLevelScripts = this.scriptTags;
    }
    checkIfElementIsScriptTag(node, parent) {
        if (parent !== this.htmlxAst && node.name === 'script') {
            this.topLevelScripts = this.topLevelScripts.filter((tag) => tag.start !== node.start || tag.end !== node.end);
        }
    }
    checkIfContainsScriptTag(node) {
        this.topLevelScripts = this.topLevelScripts.filter((tag) => !(node.start <= tag.start && node.end >= tag.end));
    }
    getTopLevelScriptTags() {
        let scriptTag = null;
        let moduleScriptTag = null;
        // should be 2 at most, one each, so using forEach is safe
        this.topLevelScripts.forEach((tag) => {
            if (tag.attributes &&
                tag.attributes.find((a) => (a.name == 'context' &&
                    a.value.length == 1 &&
                    a.value[0].raw == 'module') ||
                    a.name === 'module')) {
                moduleScriptTag = tag;
            }
            else {
                scriptTag = tag;
            }
        });
        return { scriptTag, moduleScriptTag };
    }
    blankOtherScriptTags(str) {
        this.scriptTags
            .filter((tag) => !this.topLevelScripts.includes(tag))
            .forEach((tag) => {
            str.remove(tag.start, tag.end);
        });
    }
}

function createScriptParseRequest(ts, htmlx, script, isModule) {
    return {
        fileName: isModule ? 'component.module.ts.svelte' : 'component.ts.svelte',
        sourceText: htmlx.substring(script.content.start, script.content.end),
        scriptKind: ts.ScriptKind.TS
    };
}
function getGenericsAttr(script) {
    var _a;
    return (_a = script.attributes) === null || _a === void 0 ? void 0 : _a.find((attr) => attr.name === 'generics');
}
function createGenericsParseRequest(rawGenerics) {
    return {
        fileName: 'index.ts',
        sourceText: `<${rawGenerics}>() => {}`
    };
}
function parseScriptRequest(ts, request) {
    return ts.createSourceFile(request.fileName, request.sourceText, ts.ScriptTarget.Latest, true, request.scriptKind);
}
function isInterfaceOrTypeDeclaration(ts, node) {
    return ts.isTypeAliasDeclaration(node) || ts.isInterfaceDeclaration(node);
}
function findExportKeyword(ts, node) {
    var _a;
    return ts.canHaveModifiers(node)
        ? (_a = ts.getModifiers(node)) === null || _a === void 0 ? void 0 : _a.find((x) => x.kind == ts.SyntaxKind.ExportKeyword)
        : undefined;
}
/**
 * Node is like `bla = ...` or `{bla} = ...` or `[bla] = ...`
 */
function isAssignmentBinaryExpr(ts, node) {
    return (ts.isBinaryExpression(node) &&
        node.operatorToken.kind == ts.SyntaxKind.EqualsToken &&
        (ts.isIdentifier(node.left) ||
            ts.isObjectLiteralExpression(node.left) ||
            ts.isArrayLiteralExpression(node.left)));
}
/**
 * Returns if node is like `$: bla = ...` or `$: ({bla} = ...)` or `$: [bla] = ...=`
 */
function getBinaryAssignmentExpr(ts, node) {
    if (ts.isExpressionStatement(node.statement)) {
        if (isAssignmentBinaryExpr(ts, node.statement.expression)) {
            return node.statement.expression;
        }
        if (ts.isParenthesizedExpression(node.statement.expression) &&
            isAssignmentBinaryExpr(ts, node.statement.expression.expression)) {
            return node.statement.expression.expression;
        }
    }
}
/**
 * Returns true if node is like `({bla} ..)` or `([bla] ...)`
 */
function isParenthesizedObjectOrArrayLiteralExpression(ts, node) {
    return (ts.isParenthesizedExpression(node) &&
        ts.isBinaryExpression(node.expression) &&
        (ts.isObjectLiteralExpression(node.expression.left) ||
            ts.isArrayLiteralExpression(node.expression.left)));
}
/**
 *
 * Adapted from https://github.com/Rich-Harris/periscopic/blob/d7a820b04e1f88b452313ab3e54771b352f0defb/src/index.ts#L150
 */
function extractIdentifiers(ts, node, identifiers = []) {
    if (ts.isIdentifier(node)) {
        identifiers.push(node);
    }
    else if (ts.isBindingElement(node)) {
        extractIdentifiers(ts, node.name, identifiers);
    }
    else if (isMember(ts, node)) {
        let object = node;
        while (isMember(ts, object)) {
            object = object.expression;
        }
        if (ts.isIdentifier(object)) {
            identifiers.push(object);
        }
    }
    else if (ts.isArrayBindingPattern(node) || ts.isObjectBindingPattern(node)) {
        node.elements.forEach((element) => {
            extractIdentifiers(ts, element, identifiers);
        });
    }
    else if (ts.isObjectLiteralExpression(node)) {
        node.properties.forEach((child) => {
            if (ts.isSpreadAssignment(child)) {
                extractIdentifiers(ts, child.expression, identifiers);
            }
            else if (ts.isShorthandPropertyAssignment(child)) {
                // in ts Ast { a = 1 } and { a } are both ShorthandPropertyAssignment
                extractIdentifiers(ts, child.name, identifiers);
            }
            else if (ts.isPropertyAssignment(child)) {
                // { a: b }
                extractIdentifiers(ts, child.initializer, identifiers);
            }
        });
    }
    else if (ts.isArrayLiteralExpression(node)) {
        node.elements.forEach((element) => {
            if (ts.isSpreadElement(element)) {
                extractIdentifiers(ts, element, identifiers);
            }
            else {
                extractIdentifiers(ts, element, identifiers);
            }
        });
    }
    else if (ts.isBinaryExpression(node)) {
        extractIdentifiers(ts, node.left, identifiers);
    }
    return identifiers;
}
function isMember(ts, node) {
    return ts.isElementAccessExpression(node) || ts.isPropertyAccessExpression(node);
}
/**
 * Returns variable at given level with given name,
 * if it is a variable declaration in the form of `const/let a = ..`
 */
function getVariableAtTopLevel(ts, node, identifierName) {
    for (const child of node.statements) {
        if (ts.isVariableStatement(child)) {
            const variable = child.declarationList.declarations.find((declaration) => ts.isIdentifier(declaration.name) && declaration.name.text === identifierName);
            if (variable) {
                return variable;
            }
        }
    }
}
/**
 * Get the leading multiline trivia doc of the node.
 */
function getLastLeadingDoc(ts, node) {
    var _a;
    return (_a = getLastLeadingDocComment(ts, node)) === null || _a === void 0 ? void 0 : _a.text;
}
/**
 * `getLastLeadingDoc`, with the position of the comment in the source file of the node.
 * `text` differs from the source text there if it had `@typedef` tags.
 */
function getLastLeadingDocComment(ts, node) {
    var _a;
    const nodeText = node.getFullText();
    const comments = (_a = ts
        .getLeadingCommentRanges(nodeText, 0)) === null || _a === void 0 ? void 0 : _a.filter((c) => c.kind === ts.SyntaxKind.MultiLineCommentTrivia);
    const comment = comments === null || comments === void 0 ? void 0 : comments[(comments === null || comments === void 0 ? void 0 : comments.length) - 1];
    if (comment) {
        let commentText = nodeText.substring(comment.pos, comment.end);
        const typedefTags = ts.getAllJSDocTagsOfKind(node, ts.SyntaxKind.JSDocTypedefTag);
        typedefTags
            .filter((tag) => tag.pos >= comment.pos)
            .map((tag) => nodeText.substring(tag.pos, tag.end))
            .forEach((comment) => {
            // Keep the offsets of any import tags that are omitted later when copying the doc.
            commentText = commentText.replace(comment, commentText.includes('@import') ? ' '.repeat(comment.length) : '');
        });
        return { text: commentText, pos: node.pos + comment.pos };
    }
}
/**
 * Returns true if given identifier is not the property name of an aliased import.
 * In other words: It is not `a` in `import {a as b} from ..`
 */
function isNotPropertyNameOfImport(ts, identifier) {
    return (!ts.isImportSpecifier(identifier.parent) || identifier.parent.propertyName !== identifier);
}
/**
 * Extract the variable names that are assigned to out of a labeled statement.
 */
function getNamesFromLabeledStatement(ts, node) {
    var _a;
    const leftHandSide = (_a = getBinaryAssignmentExpr(ts, node)) === null || _a === void 0 ? void 0 : _a.left;
    if (!leftHandSide) {
        return [];
    }
    return (extractIdentifiers(ts, leftHandSide)
        .map((id) => id.text)
        // svelte won't let you create a variable with $ prefix (reserved for stores)
        .filter((name) => !name.startsWith('$')));
}
/**
 * move node to top of script so they appear outside our render function
 */
function moveNode(ts, node, str, astOffset, scriptStart, sourceFile) {
    var _a;
    const scanner = ts.createScanner(sourceFile.languageVersion, 
    /*skipTrivia*/ false, sourceFile.languageVariant);
    const comments = (_a = ts.getLeadingCommentRanges(node.getFullText(), 0)) !== null && _a !== void 0 ? _a : [];
    if (!comments.some((comment) => comment.hasTrailingNewLine) &&
        isNewGroup(ts, sourceFile, node, scanner)) {
        str.appendRight(node.getStart() + astOffset, '\n');
    }
    for (const comment of comments) {
        const commentEnd = node.pos + comment.end + astOffset;
        str.move(node.pos + comment.pos + astOffset, commentEnd, scriptStart + 1);
        if (comment.hasTrailingNewLine) {
            str.overwrite(commentEnd - 1, commentEnd, str.original[commentEnd - 1] + '\n');
        }
    }
    str.move(node.getStart() + astOffset, node.end + astOffset, scriptStart + 1);
    //add in a \n
    const originalEndChar = str.original[node.end + astOffset - 1];
    str.overwrite(node.end + astOffset - 1, node.end + astOffset, originalEndChar + '\n');
}
/**
 * adopted from https://github.com/microsoft/TypeScript/blob/6e0447fdf165b1cec9fc80802abcc15bd23a268f/src/services/organizeImports.ts#L111
 */
function isNewGroup(ts, sourceFile, topLevelImportDecl, scanner) {
    const startPos = topLevelImportDecl.getFullStart();
    const endPos = topLevelImportDecl.getStart();
    scanner.setText(sourceFile.text, startPos, endPos - startPos);
    let numberOfNewLines = 0;
    while (scanner.getTokenPos() < endPos) {
        const tokenKind = scanner.scan();
        if (tokenKind === ts.SyntaxKind.NewLineTrivia) {
            numberOfNewLines++;
            if (numberOfNewLines >= 2) {
                return true;
            }
        }
    }
    return false;
}
function getTopLevelImports(ts, sourceFile) {
    return sourceFile.statements.filter(ts.isImportDeclaration).sort((a, b) => a.end - b.end);
}
function nextLineOrNonWhitespace(ts, text, pos) {
    let nextCharCode = text.charCodeAt(pos);
    while (ts.isWhiteSpaceSingleLine(nextCharCode)) {
        pos++;
        nextCharCode = text.charCodeAt(pos);
    }
    if (nextCharCode === /*\r*/ 13) {
        pos++;
        nextCharCode = text.charCodeAt(pos);
    }
    if (nextCharCode === /*\n*/ 10) {
        pos++;
    }
    return pos;
}

/**
 * Get the constructor type of a component node
 * @param node The component node to infer the this type from
 * @param thisValue If node is svelte:component, you may pass the value
 *                  of this={..} to use that instead of the more general componentType
 */
function getTypeForComponent(node) {
    if (node.name === 'svelte:component' || node.name === 'svelte:self') {
        return '__sveltets_1_componentType()';
    }
    else {
        return node.name;
    }
}
function attributeStrValueAsJsExpression(attr) {
    if (attr.value.length == 0) {
        return "''"; //wut?
    }
    //handle single value
    if (attr.value.length == 1) {
        const attrVal = attr.value[0];
        if (attrVal.type == 'Text') {
            return '"' + attrVal.raw + '"';
        }
    }
    // we have multiple attribute values, so we know we are building a string out of them.
    // so return a dummy string, it will typecheck the same :)
    return '"__svelte_ts_string"';
}
function is$$SlotsDeclaration(ts, node) {
    return isInterfaceOrTypeDeclaration(ts, node) && node.name.text === '$$Slots';
}
class SlotHandler {
    constructor(htmlx) {
        this.htmlx = htmlx;
        this.slots = new Map();
        this.resolved = new Map();
        this.resolvedExpression = new Map();
    }
    resolve(identifierDef, initExpression, scope) {
        let resolved = this.resolved.get(identifierDef);
        if (resolved) {
            return resolved;
        }
        resolved = this.getResolveExpressionStr(identifierDef, scope, initExpression);
        if (resolved) {
            this.resolved.set(identifierDef, resolved);
        }
        return resolved;
    }
    /**
     * Returns a string which expresses the given identifier unpacked to
     * the top level in order to express the slot types correctly later on.
     *
     * Example: {#each items as item} ---> __sveltets_2_unwrapArr(items)
     */
    getResolveExpressionStr(identifierDef, scope, initExpression) {
        const { name } = identifierDef;
        const owner = scope.getOwner(name);
        if ((owner === null || owner === void 0 ? void 0 : owner.type) === 'CatchBlock') {
            return '__sveltets_2_any({})';
        }
        // list.map(list => list.someProperty)
        // initExpression's scope should the parent scope of identifier scope
        else if ((owner === null || owner === void 0 ? void 0 : owner.type) === 'ThenBlock') {
            const resolvedExpression = this.resolveExpression(initExpression, scope.parent);
            return `__sveltets_2_unwrapPromiseLike(${resolvedExpression})`;
        }
        else if ((owner === null || owner === void 0 ? void 0 : owner.type) === 'EachBlock') {
            const resolvedExpression = this.resolveExpression(initExpression, scope.parent);
            return `__sveltets_2_unwrapArr(${resolvedExpression})`;
        }
        return null;
    }
    resolveDestructuringAssignment(destructuringNode, identifiers, initExpression, scope) {
        const destructuring = this.htmlx.slice(destructuringNode.start, destructuringNode.end);
        identifiers.forEach((identifier) => {
            const resolved = this.getResolveExpressionStr(identifier, scope, initExpression);
            if (resolved) {
                this.resolved.set(identifier, `((${destructuring}) => ${identifier.name})(${resolved})`);
            }
        });
    }
    resolveDestructuringAssignmentForLet(destructuringNode, identifiers, letNode, component, slotName) {
        const destructuring = this.htmlx.slice(destructuringNode.start, destructuringNode.end);
        identifiers.forEach((identifier) => {
            const resolved = this.getResolveExpressionStrForLet(letNode, component, slotName);
            this.resolved.set(identifier, `((${destructuring}) => ${identifier.name})(${resolved})`);
        });
    }
    getResolveExpressionStrForLet(letNode, component, slotName) {
        return `${getSingleSlotDef(component, slotName)}.${letNode.name}`;
    }
    resolveLet(letNode, identifierDef, component, slotName) {
        let resolved = this.resolved.get(identifierDef);
        if (resolved) {
            return resolved;
        }
        resolved = this.getResolveExpressionStrForLet(letNode, component, slotName);
        this.resolved.set(identifierDef, resolved);
        return resolved;
    }
    getSlotConsumerOfComponent(component) {
        var _a;
        let result = (_a = this.getLetNodes(component, 'default')) !== null && _a !== void 0 ? _a : [];
        for (const child of component.children) {
            const slotName = getSlotName(child);
            if (slotName) {
                const letNodes = this.getLetNodes(child, slotName);
                if (letNodes === null || letNodes === void 0 ? void 0 : letNodes.length) {
                    result = result.concat(letNodes);
                }
            }
        }
        return result;
    }
    getLetNodes(child, slotName) {
        var _a;
        const letNodes = ((_a = child === null || child === void 0 ? void 0 : child.attributes) !== null && _a !== void 0 ? _a : []).filter((attr) => attr.type === 'Let');
        return letNodes === null || letNodes === void 0 ? void 0 : letNodes.map((letNode) => ({
            letNode,
            slotName
        }));
    }
    /**
     * Resolves the slot expression to a string that can be used
     * in the props-object in the return type of the render function
     */
    resolveExpression(expression, scope) {
        let resolved = this.resolvedExpression.get(expression);
        if (resolved) {
            return resolved;
        }
        const strForExpression = new MagicString(this.htmlx);
        const identifiers = [];
        const objectShortHands = [];
        walk(expression, {
            enter(node, parent, prop) {
                if (node.type === 'Identifier') {
                    if (parent) {
                        if (isMember$1(parent, prop)) {
                            return;
                        }
                        if (isObjectKey(parent, prop)) {
                            return;
                        }
                        if (isObjectValue(parent, prop)) {
                            // { value }
                            if (isObjectValueShortHand(parent)) {
                                this.skip();
                                objectShortHands.push(node);
                                return;
                            }
                        }
                    }
                    this.skip();
                    identifiers.push(node);
                }
            }
        });
        const getOverwrite = (name) => {
            const init = scope.getInit(name);
            return init ? this.resolved.get(init) : name;
        };
        for (const identifier of objectShortHands) {
            const { end, name } = identifier;
            const value = getOverwrite(name);
            strForExpression.appendLeft(end, `:${value}`);
        }
        for (const identifier of identifiers) {
            const { start, end, name } = identifier;
            const value = getOverwrite(name);
            strForExpression.overwrite(start, end, value);
        }
        resolved = strForExpression.slice(expression.start, expression.end);
        this.resolvedExpression.set(expression, resolved);
        return resolved;
    }
    handleSlot(node, scope) {
        var _a;
        const nameAttr = node.attributes.find((a) => a.name == 'name');
        const slotName = nameAttr ? nameAttr.value[0].raw : 'default';
        //collect attributes
        const attributes = new Map();
        for (const attr of node.attributes) {
            if (attr.name == 'name') {
                continue;
            }
            if (attr.type === 'Spread') {
                const rawName = attr.expression.name;
                const init = scope.getInit(rawName);
                const name = init ? this.resolved.get(init) : rawName;
                attributes.set(`__spread__${name}`, name);
            }
            if (!((_a = attr.value) === null || _a === void 0 ? void 0 : _a.length)) {
                continue;
            }
            if (attributeValueIsString(attr)) {
                attributes.set(attr.name, attributeStrValueAsJsExpression(attr));
                continue;
            }
            attributes.set(attr.name, this.resolveAttr(attr, scope));
        }
        this.slots.set(slotName, attributes);
    }
    getSlotDef() {
        return this.slots;
    }
    resolveAttr(attr, scope) {
        const attrVal = attr.value[0];
        if (!attrVal) {
            return null;
        }
        if (attrVal.type == 'AttributeShorthand') {
            const { name } = attrVal.expression;
            const init = scope.getInit(name);
            const resolved = this.resolved.get(init);
            return resolved !== null && resolved !== void 0 ? resolved : name;
        }
        if (attrVal.type == 'MustacheTag') {
            return this.resolveExpression(attrVal.expression, scope);
        }
        throw Error('Unknown attribute value type:' + attrVal.type);
    }
}
function getSingleSlotDef(componentNode, slotName) {
    // In contrast to getSingleSlotDef in htmlx2jsx, use a simple instanceOf-transformation here.
    // This means that if someone forwards a slot whose type can only be infered from the input properties
    // because there's a generic relationship, then that slot type is of type any or unknown.
    // This is a limitation which could be tackled later. The problem is that in contrast to the transformation
    // in htmlx2jsx, we cannot know for sure that all properties we would generate the component with exist
    // in this scope, some could have been generated through each/await blocks or other lets.
    const componentType = getTypeForComponent(componentNode);
    return `__sveltets_2_instanceOf(${componentType}).$$slot_def['${slotName}']`;
}

/**
 * adopted from https://github.com/sveltejs/svelte/blob/master/src/compiler/compile/nodes/shared/TemplateScope.ts
 */
class TemplateScope {
    constructor(parent) {
        this.owners = new Map();
        this.inits = new Map();
        this.parent = parent;
        this.names = new Set(parent ? parent.names : []);
    }
    addMany(inits, owner) {
        inits.forEach((item) => this.add(item, owner));
        return this;
    }
    add(init, owner) {
        const { name } = init;
        this.names.add(name);
        this.inits.set(name, init);
        this.owners.set(name, owner);
        return this;
    }
    child() {
        const child = new TemplateScope(this);
        return child;
    }
    getOwner(name) {
        var _a;
        return this.owners.get(name) || ((_a = this.parent) === null || _a === void 0 ? void 0 : _a.getOwner(name));
    }
    getInit(name) {
        var _a;
        return this.inits.get(name) || ((_a = this.parent) === null || _a === void 0 ? void 0 : _a.getInit(name));
    }
    isLet(name) {
        const owner = this.getOwner(name);
        return owner && (owner.type === 'Element' || owner.type === 'InlineComponent');
    }
}

function isReference(node, parent) {
    if (node.type === 'MemberExpression') {
        return !node.computed && isReference(node.object, node);
    }
    if (node.type === 'Identifier') {
        if (!parent)
            return true;
        switch (parent.type) {
            // disregard `bar` in `foo.bar`
            case 'MemberExpression': return parent.computed || node === parent.object;
            // disregard the `foo` in `class {foo(){}}` but keep it in `class {[foo](){}}`
            case 'MethodDefinition': return parent.computed;
            // disregard the `foo` in `class {foo=bar}` but keep it in `class {[foo]=bar}` and `class {bar=foo}`
            case 'FieldDefinition': return parent.computed || node === parent.value;
            // disregard the `bar` in `{ bar: foo }`, but keep it in `{ [bar]: foo }`
            case 'Property': return parent.computed || node === parent.value;
            // disregard the `bar` in `export { foo as bar }` or
            // the foo in `import { foo as bar }`
            case 'ExportSpecifier':
            case 'ImportSpecifier': return node === parent.local;
            // disregard the `foo` in `foo: while (...) { ... break foo; ... continue foo;}`
            case 'LabeledStatement':
            case 'BreakStatement':
            case 'ContinueStatement': return false;
            default: return true;
        }
    }
    return false;
}

// @ts-check

/** @typedef { import('estree').Node} Node */
/** @typedef { import('estree').VariableDeclaration} VariableDeclaration */
/** @typedef { import('estree').ClassDeclaration} ClassDeclaration */
/** @typedef { import('estree').VariableDeclarator} VariableDeclarator */
/** @typedef { import('estree').Property} Property */
/** @typedef { import('estree').RestElement} RestElement */
/** @typedef { import('estree').Identifier} Identifier */

/**
 *
 * @param {Node} expression
 */
function analyze(expression) {
	/** @type {WeakMap<Node, Scope>} */
	const map = new WeakMap();

	/** @type {Map<string, Node>} */
	const globals = new Map();

	const scope = new Scope(null, false);

	/** @type {[Scope, Identifier][]} */
	const references = [];
	let current_scope = scope;

	walk(expression, {
		/**
		 *
		 * @param {Node} node
		 * @param {Node} parent
		 */
		enter(node, parent) {
			switch (node.type) {
				case 'Identifier':
					if (isReference(node, parent)) {
						references.push([current_scope, node]);
					}
					break;

				case 'ImportDeclaration':
					node.specifiers.forEach((specifier) => {
						current_scope.declarations.set(specifier.local.name, specifier);
					});
					break;

				case 'FunctionExpression':
				case 'FunctionDeclaration':
				case 'ArrowFunctionExpression':
					if (node.type === 'FunctionDeclaration') {
						if (node.id) {
							current_scope.declarations.set(node.id.name, node);
						}

						map.set(node, current_scope = new Scope(current_scope, false));
					} else {
						map.set(node, current_scope = new Scope(current_scope, false));

						if (node.type === 'FunctionExpression' && node.id) {
							current_scope.declarations.set(node.id.name, node);
						}
					}

					node.params.forEach(param => {
						extract_names(param).forEach(name => {
							current_scope.declarations.set(name, node);
						});
					});
					break;

				case 'ForStatement':
				case 'ForInStatement':
				case 'ForOfStatement':
					map.set(node, current_scope = new Scope(current_scope, true));
					break;

				case 'BlockStatement':
					map.set(node, current_scope = new Scope(current_scope, true));
					break;

				case 'ClassDeclaration':
				case 'VariableDeclaration':
					current_scope.add_declaration(node);
					break;

				case 'CatchClause':
					map.set(node, current_scope = new Scope(current_scope, true));

					if (node.param) {
						extract_names(node.param).forEach(name => {
							current_scope.declarations.set(name, node.param);
						});
					}
					break;
			}
		},

		/**
		 *
		 * @param {Node} node
		 */
		leave(node) {
			if (map.has(node)) {
				current_scope = current_scope.parent;
			}
		}
	});

	for (let i = references.length - 1; i >= 0; --i) {
		const [scope, reference] = references[i];

		if (!scope.references.has(reference.name)) {
			add_reference(scope, reference.name);

			if (!scope.find_owner(reference.name)) {
				globals.set(reference.name, reference);
			}
		}
	}

	return { map, scope, globals };
}

/**
 *
 * @param {Scope} scope
 * @param {string} name
 */
function add_reference(scope, name) {
	scope.references.add(name);
	if (scope.parent) add_reference(scope.parent, name);
}

class Scope {
	constructor(parent, block) {
		/** @type {Scope | null} */
		this.parent = parent;

		/** @type {boolean} */
		this.block = block;

		/** @type {Map<string, Node>} */
		this.declarations = new Map();

		/** @type {Set<string>} */
		this.initialised_declarations = new Set();

		/** @type {Set<string>} */
		this.references = new Set();
	}

	/**
	 *
	 * @param {VariableDeclaration | ClassDeclaration} node
	 */
	add_declaration(node) {
		if (node.type === 'VariableDeclaration') {
			if (node.kind === 'var' && this.block && this.parent) {
				this.parent.add_declaration(node);
			} else {
				/**
				 *
				 * @param {VariableDeclarator} declarator
				 */
				const handle_declarator = (declarator) => {
					extract_names(declarator.id).forEach(name => {
						this.declarations.set(name, node);
						if (declarator.init) this.initialised_declarations.add(name);
					});				};

				node.declarations.forEach(handle_declarator);
			}
		} else if (node.id) {
			this.declarations.set(node.id.name, node);
		}
	}

	/**
	 *
	 * @param {string} name
	 * @returns {Scope | null}
	 */
	find_owner(name) {
		if (this.declarations.has(name)) return this;
		return this.parent && this.parent.find_owner(name);
	}

	/**
	 *
	 * @param {string} name
	 * @returns {boolean}
	 */
	has(name) {
		return (
			this.declarations.has(name) || (!!this.parent && this.parent.has(name))
		);
	}
}

/**
 *
 * @param {Node} param
 * @returns {string[]}
 */
function extract_names(param) {
	return extract_identifiers(param).map(node => node.name);
}

/**
 *
 * @param {Node} param
 * @param {Identifier[]} nodes
 * @returns {Identifier[]}
 */
function extract_identifiers(param, nodes = []) {
	switch (param.type) {
		case 'Identifier':
			nodes.push(param);
			break;

		case 'MemberExpression':
			let object = param;
			while (object.type === 'MemberExpression') {
				object = /** @type {any} */ (object.object);
			}
			nodes.push(/** @type {any} */ (object));
			break;

		case 'ObjectPattern':
			/**
			 *
			 * @param {Property | RestElement} prop
			 */
			const handle_prop = (prop) => {
				if (prop.type === 'RestElement') {
					extract_identifiers(prop.argument, nodes);
				} else {
					extract_identifiers(prop.value, nodes);
				}
			};

			param.properties.forEach(handle_prop);
			break;

		case 'ArrayPattern':
			/**
			 *
			 * @param {Node} element
			 */
			const handle_element = (element) => {
				if (element) extract_identifiers(element, nodes);
			};

			param.elements.forEach(handle_element);
			break;

		case 'RestElement':
			extract_identifiers(param.argument, nodes);
			break;

		case 'AssignmentPattern':
			extract_identifiers(param.left, nodes);
			break;
	}

	return nodes;
}

function handleScopeAndResolveForSlot({ identifierDef, initExpression, owner, slotHandler, templateScope }) {
    if (isIdentifier(identifierDef)) {
        templateScope.add(identifierDef, owner);
        slotHandler.resolve(identifierDef, initExpression, templateScope);
    }
    if (isDestructuringPatterns(identifierDef)) {
        // the node object is returned as-it with no mutation
        const identifiers = extract_identifiers(identifierDef);
        templateScope.addMany(identifiers, owner);
        slotHandler.resolveDestructuringAssignment(identifierDef, identifiers, initExpression, templateScope);
    }
}
function handleScopeAndResolveLetVarForSlot({ letNode, component, slotName, templateScope, slotHandler }) {
    const { expression } = letNode;
    // <Component let:a>
    if (!expression) {
        templateScope.add(letNode, component);
        slotHandler.resolveLet(letNode, letNode, component, slotName);
    }
    else {
        if (isIdentifier(expression)) {
            templateScope.add(expression, component);
            slotHandler.resolveLet(letNode, expression, component, slotName);
        }
        const expForExtract = { ...expression };
        // https://github.com/sveltejs/svelte/blob/3a37de364bfbe75202d8e9fcef9e76b9ce6faaa2/src/compiler/compile/nodes/Let.ts#L37
        if (expression.type === 'ArrayExpression') {
            expForExtract.type = 'ArrayPattern';
        }
        else if (expression.type === 'ObjectExpression') {
            expForExtract.type = 'ObjectPattern';
        }
        if (isDestructuringPatterns(expForExtract)) {
            const identifiers = extract_identifiers(expForExtract);
            templateScope.addMany(identifiers, component);
            slotHandler.resolveDestructuringAssignmentForLet(expForExtract, identifiers, letNode, component, slotName);
        }
    }
}

class EventHandler {
    constructor() {
        this.bubbledEvents = new Map();
        this.callees = [];
    }
    handleEventHandler(node, parent) {
        const eventName = node.name;
        // pass-through/ bubble
        if (!node.expression) {
            if (parent.type === 'InlineComponent') {
                if (parent.name !== 'svelte:self') {
                    this.handleEventHandlerBubble(parent, eventName);
                }
                return;
            }
            this.bubbledEvents.set(eventName, getEventDefExpressionForNonComponent(eventName, parent));
        }
    }
    handleIdentifier(node, parent, prop) {
        if (prop === 'callee') {
            this.callees.push({ name: node.name, parent });
        }
    }
    getBubbledEvents() {
        return this.bubbledEvents;
    }
    getDispatchedEventsForIdentifier(name) {
        const eventNames = new Set();
        this.callees.forEach((callee) => {
            if (callee.name === name) {
                const [name] = callee.parent.arguments;
                if (name.value !== undefined) {
                    eventNames.add(name.value);
                }
            }
        });
        return eventNames;
    }
    bubbledEventsAsStrings() {
        return Array.from(this.bubbledEvents.entries()).map(eventMapEntryToString);
    }
    handleEventHandlerBubble(parent, eventName) {
        const componentEventDef = `__sveltets_2_instanceOf(${parent.name})`;
        const exp = `__sveltets_2_bubbleEventDef(${componentEventDef}.$$events_def, '${eventName}')`;
        const exist = this.bubbledEvents.get(eventName);
        this.bubbledEvents.set(eventName, exist ? [].concat(exist, exp) : exp);
    }
}
function getEventDefExpressionForNonComponent(eventName, ele) {
    switch (ele.type) {
        case 'Element':
            return `__sveltets_2_mapElementEvent('${eventName}')`;
        case 'Body':
            return `__sveltets_2_mapBodyEvent('${eventName}')`;
        case 'Window':
            return `__sveltets_2_mapWindowEvent('${eventName}')`;
    }
}
function eventMapEntryToString([eventName, expression]) {
    return `'${eventName}':${Array.isArray(expression) ? `__sveltets_2_unionType(${expression.join(',')})` : expression}`;
}

function is$$EventsDeclaration(ts, node) {
    return isInterfaceOrTypeDeclaration(ts, node) && node.name.text === '$$Events';
}
/**
 * This class accumulates all events that are dispatched from the component.
 * It also tracks bubbled/forwarded events.
 *
 * It can not track events which are not fired through a variable
 * which was not instantiated within the component with `createEventDispatcher`.
 * This means that event dispatchers which are defined outside of the component and then imported do not get picked up.
 *
 * The logic is as follows:
 * - If there exists a ComponentEvents interface definition, use that and skip the rest
 * - Else first try to find the `createEventDispatcher` import
 * - If it exists, try to find the variables where `createEventDispatcher()` is assigned to
 * - For each variable found, try to find out if it's typed.
 *   - If yes, extract the event names and the event types from it
 *   - If no, track all invocations of it to get the event names
 */
class ComponentEvents {
    get eventsClass() {
        return this.componentEventsInterface.isPresent()
            ? this.componentEventsInterface
            : this.componentEventsFromEventsMap;
    }
    constructor(ts, eventHandler, strictEvents, str) {
        this.strictEvents = strictEvents;
        this.str = str;
        this.componentEventsInterface = new ComponentEventsFromInterface(ts);
        this.componentEventsFromEventsMap = new ComponentEventsFromEventsMap(ts, eventHandler);
    }
    /**
     * Collect state and create the API which will be part
     * of the return object of the `svelte2tsx` function.
     */
    createAPI() {
        const entries = [];
        const iterableEntries = this.eventsClass.events.entries();
        for (const entry of iterableEntries) {
            entries.push({ name: entry[0], ...entry[1] });
        }
        return {
            getAll() {
                return entries;
            }
        };
    }
    toDefString() {
        return this.eventsClass.toDefString();
    }
    registerPublicTypes(hoistableInterfaces, allowedGenerics) {
        if (!this.componentEventsInterface.isPresent()) {
            this.componentEventsFromEventsMap.registerPublicTypes(hoistableInterfaces, allowedGenerics);
        }
    }
    toTypeString(hoistableInterfaces, isRunesMode, allowedGenerics) {
        if (this.componentEventsInterface.isPresent()) {
            return undefined;
        }
        return this.componentEventsFromEventsMap.toTypeString(hoistableInterfaces, this.hasStrictEvents() || isRunesMode, allowedGenerics);
    }
    setComponentEventsInterface(node, astOffset) {
        this.componentEventsInterface.setComponentEventsInterface(node, this.str, astOffset);
    }
    hasEvents() {
        return this.eventsClass.events.size > 0;
    }
    hasStrictEvents() {
        return this.componentEventsInterface.isPresent() || this.strictEvents;
    }
    checkIfImportIsEventDispatcher(node) {
        this.componentEventsFromEventsMap.checkIfImportIsEventDispatcher(node);
        this.componentEventsInterface.checkIfImportIsEventDispatcher(node);
    }
    checkIfIsStringLiteralDeclaration(node) {
        this.componentEventsFromEventsMap.checkIfIsStringLiteralDeclaration(node);
    }
    /**
     * `astOffset` and `spanMapGenerator`: in declaration mode, the copy of the dispatcher's type
     * argument in the events type maps to it
     */
    checkIfDeclarationInstantiatedEventDispatcher(node, astOffset = 0, spanMapGenerator) {
        this.componentEventsFromEventsMap.checkIfDeclarationInstantiatedEventDispatcher(node, astOffset, spanMapGenerator);
        this.componentEventsInterface.checkIfDeclarationInstantiatedEventDispatcher(node);
    }
    checkIfCallExpressionIsDispatch(node) {
        this.componentEventsFromEventsMap.checkIfCallExpressionIsDispatch(node);
    }
}
class ComponentEventsFromInterface {
    constructor(ts) {
        this.ts = ts;
        this.events = new Map();
        this.eventDispatcherImport = '';
    }
    setComponentEventsInterface(node, str, astOffset) {
        this.str = str;
        this.astOffset = astOffset;
        this.events = this.extractEvents(node);
    }
    checkIfImportIsEventDispatcher(node) {
        if (this.eventDispatcherImport) {
            return;
        }
        this.eventDispatcherImport = checkIfImportIsEventDispatcher(this.ts, node);
    }
    checkIfDeclarationInstantiatedEventDispatcher(node) {
        if (!this.isPresent()) {
            return;
        }
        const result = checkIfDeclarationInstantiatedEventDispatcher(this.ts, node, this.eventDispatcherImport);
        if (!result) {
            return;
        }
        const { dispatcherTyping, dispatcherCreationExpr } = result;
        if (!dispatcherTyping) {
            this.str.prependLeft(dispatcherCreationExpr.expression.getEnd() + this.astOffset, '<__sveltets_2_CustomEvents<$$Events>>');
        }
    }
    toDefString() {
        return this.isPresent() ? '{} as unknown as $$Events' : undefined;
    }
    isPresent() {
        return !!this.str;
    }
    extractEvents(node) {
        const map = new Map();
        if (this.ts.isInterfaceDeclaration(node)) {
            this.extractProperties(node.members, map);
        }
        else {
            if (this.ts.isTypeLiteralNode(node.type)) {
                this.extractProperties(node.type.members, map);
            }
            else if (this.ts.isIntersectionTypeNode(node.type)) {
                node.type.types.forEach((type) => {
                    if (this.ts.isTypeLiteralNode(type)) {
                        this.extractProperties(type.members, map);
                    }
                });
            }
        }
        return map;
    }
    extractProperties(members, map) {
        members.filter(this.ts.isPropertySignature).forEach((member) => {
            var _a;
            map.set(getName(this.ts, member.name), {
                type: ((_a = member.type) === null || _a === void 0 ? void 0 : _a.getText()) || 'Event',
                doc: getDoc(this.ts, member)
            });
        });
    }
}
class ComponentEventsFromEventsMap {
    constructor(ts, eventHandler) {
        this.ts = ts;
        this.eventHandler = eventHandler;
        this.events = new Map();
        this.dispatchedEvents = new Set();
        this.stringVars = new Map();
        this.eventDispatcherImport = '';
        this.eventDispatchers = [];
        this.events = this.extractEvents(eventHandler);
    }
    checkIfImportIsEventDispatcher(node) {
        if (this.eventDispatcherImport) {
            return;
        }
        this.eventDispatcherImport = checkIfImportIsEventDispatcher(this.ts, node);
    }
    checkIfIsStringLiteralDeclaration(node) {
        if (this.ts.isIdentifier(node.name) &&
            node.initializer &&
            this.ts.isStringLiteral(node.initializer)) {
            this.stringVars.set(node.name.text, node.initializer.text);
        }
    }
    checkIfDeclarationInstantiatedEventDispatcher(node, astOffset, spanMapGenerator) {
        const result = checkIfDeclarationInstantiatedEventDispatcher(this.ts, node, this.eventDispatcherImport);
        if (!result) {
            return;
        }
        const { dispatcherTyping, dispatcherName } = result;
        if (dispatcherTyping) {
            this.eventDispatchers.push({
                name: dispatcherName,
                typingNode: dispatcherTyping,
                typing: mapCopy(spanMapGenerator, dispatcherTyping.getText(), astOffset + dispatcherTyping.getStart())
            });
            if (this.ts.isTypeLiteralNode(dispatcherTyping)) {
                dispatcherTyping.members.filter(this.ts.isPropertySignature).forEach((member) => {
                    var _a;
                    this.addToEvents(getName(this.ts, member.name), {
                        type: `CustomEvent<${((_a = member.type) === null || _a === void 0 ? void 0 : _a.getText()) || 'any'}>`,
                        doc: getDoc(this.ts, member)
                    });
                });
            }
        }
        else {
            this.eventDispatchers.push({ name: dispatcherName });
            this.eventHandler
                .getDispatchedEventsForIdentifier(dispatcherName)
                .forEach((evtName) => {
                this.addToEvents(evtName);
                this.dispatchedEvents.add(evtName);
            });
        }
    }
    checkIfCallExpressionIsDispatch(node) {
        if (this.eventDispatchers.some((dispatcher) => !dispatcher.typing &&
            this.ts.isIdentifier(node.expression) &&
            node.expression.text === dispatcher.name)) {
            const firstArg = node.arguments[0];
            if (this.ts.isStringLiteral(firstArg)) {
                this.addToEvents(firstArg.text);
                this.dispatchedEvents.add(firstArg.text);
            }
            else if (this.ts.isIdentifier(firstArg)) {
                const str = this.stringVars.get(firstArg.text);
                if (str) {
                    this.addToEvents(str);
                    this.dispatchedEvents.add(str);
                }
            }
        }
    }
    addToEvents(eventName, info = { type: 'CustomEvent<any>' }) {
        if (this.events.has(eventName)) {
            // If there are multiple definitions, merge them by falling back to any-typing
            this.events.set(eventName, { type: 'CustomEvent<any>' });
            this.dispatchedEvents.add(eventName);
        }
        else {
            this.events.set(eventName, info);
        }
    }
    toDefString() {
        return ('{' +
            [
                ...this.eventDispatchers
                    .map((dispatcher) => dispatcher.typing &&
                    `...__sveltets_2_toEventTypings<${dispatcher.typing}>()`)
                    .filter((str) => !!str),
                ...this.eventHandler.bubbledEventsAsStrings(),
                ...[...this.dispatchedEvents.keys()].map((e) => `'${e}': __sveltets_2_customEvent`)
            ].join(', ') +
            '}');
    }
    registerPublicTypes(hoistableInterfaces, allowedGenerics) {
        for (const dispatcher of this.eventDispatchers) {
            if (dispatcher.typingNode) {
                hoistableInterfaces.addPublicTypeNodes([dispatcher.typingNode], allowedGenerics);
            }
        }
    }
    toTypeString(hoistableInterfaces, strict, allowedGenerics) {
        const typedDispatchers = this.eventDispatchers.filter((d) => d.typingNode);
        const bubbled = this.eventHandler.getBubbledEvents();
        let baseType;
        if (typedDispatchers.length > 0) {
            // Multiple typed dispatchers or mixing with bubbled/dispatched events uses object
            // spread overwrite semantics rather than intersection; fall back to inference.
            if (typedDispatchers.length > 1 || bubbled.size > 0 || this.dispatchedEvents.size > 0) {
                return undefined;
            }
            const dispatcher = typedDispatchers[0];
            if (!hoistableInterfaces.canReferenceTypeNodeAtModuleLevel(dispatcher.typingNode, allowedGenerics)) {
                return undefined;
            }
            baseType = `{ [Key in keyof (${dispatcher.typing})]: CustomEvent<(${dispatcher.typing})[Key]> }`;
        }
        else {
            const objEntries = [];
            for (const [eventName, expr] of bubbled.entries()) {
                if (this.dispatchedEvents.has(eventName)) {
                    return undefined;
                }
                const exprs = Array.isArray(expr) ? expr : [expr];
                const mappedTypes = [];
                for (const item of exprs) {
                    const mapped = mapNonComponentEventExprToType(item);
                    if (!mapped) {
                        return undefined;
                    }
                    mappedTypes.push(mapped);
                }
                objEntries.push(`'${eventName}': ${mappedTypes.join(' | ')}`);
            }
            for (const eventName of this.dispatchedEvents.keys()) {
                objEntries.push(`'${eventName}': CustomEvent<any>`);
            }
            if (objEntries.length > 0) {
                baseType = `{ ${objEntries.join(', ')} }`;
            }
        }
        if (!strict) {
            const anyEvent = '{ [evt: string]: CustomEvent<any> }';
            return baseType ? `${baseType} & ${anyEvent}` : anyEvent;
        }
        return baseType !== null && baseType !== void 0 ? baseType : '{}';
    }
    extractEvents(eventHandler) {
        const map = new Map();
        for (const name of eventHandler.getBubbledEvents().keys()) {
            map.set(name, { type: 'Event' });
        }
        return map;
    }
}
function getName(ts, prop) {
    if (ts.isIdentifier(prop) || ts.isStringLiteral(prop)) {
        return prop.text;
    }
    if (ts.isComputedPropertyName(prop)) {
        if (ts.isIdentifier(prop.expression)) {
            const identifierName = prop.expression.text;
            const identifierValue = getIdentifierValue(ts, prop, identifierName);
            if (!identifierValue) {
                throwError$1(prop);
            }
            return identifierValue;
        }
    }
    throwError$1(prop);
}
function getIdentifierValue(ts, prop, identifierName) {
    const variable = getVariableAtTopLevel(ts, prop.getSourceFile(), identifierName);
    if (variable && ts.isStringLiteral(variable.initializer)) {
        return variable.initializer.text;
    }
}
function throwError$1(prop) {
    const error = new Error('The ComponentEvents interface can only have properties of type ' +
        'Identifier, StringLiteral or ComputedPropertyName. ' +
        'In case of ComputedPropertyName, ' +
        'it must be a const declared within the component and initialized with a string.');
    error.start = toLineColumn(prop.getStart());
    error.end = toLineColumn(prop.getEnd());
    throw error;
    function toLineColumn(pos) {
        const lineChar = prop.getSourceFile().getLineAndCharacterOfPosition(pos);
        return {
            line: lineChar.line + 1,
            column: lineChar.character
        };
    }
}
function getDoc(ts, member) {
    let doc = undefined;
    const comment = getLastLeadingDoc(ts, member);
    if (comment) {
        doc = comment
            .split('\n')
            .map((line) => 
        // Remove /** */
        line
            .replace(/\s*\/\*\*/, '')
            .replace(/\s*\*\//, '')
            .replace(/\s*\*/, '')
            .trim())
            .join('\n');
    }
    return doc;
}
function checkIfImportIsEventDispatcher(ts, node) {
    var _a;
    if (ts.isStringLiteral(node.moduleSpecifier) && node.moduleSpecifier.text !== 'svelte') {
        return;
    }
    const namedImports = (_a = node.importClause) === null || _a === void 0 ? void 0 : _a.namedBindings;
    if (namedImports && ts.isNamedImports(namedImports)) {
        const eventDispatcherImport = namedImports.elements.find(
        // If it's an aliased import, propertyName is set
        (el) => (el.propertyName || el.name).text === 'createEventDispatcher');
        if (eventDispatcherImport) {
            return eventDispatcherImport.name.text;
        }
    }
}
function checkIfDeclarationInstantiatedEventDispatcher(ts, node, eventDispatcherImport) {
    var _a;
    if (!ts.isIdentifier(node.name) || !node.initializer) {
        return;
    }
    if (ts.isCallExpression(node.initializer) &&
        ts.isIdentifier(node.initializer.expression) &&
        node.initializer.expression.text === eventDispatcherImport) {
        const dispatcherName = node.name.text;
        const dispatcherTyping = (_a = node.initializer.typeArguments) === null || _a === void 0 ? void 0 : _a[0];
        return {
            dispatcherName,
            dispatcherTyping,
            dispatcherCreationExpr: node.initializer
        };
    }
}
function mapNonComponentEventExprToType(expr) {
    const match = /^__sveltets_2_map(Element|Body|Window)Event\('([^']*)'\)$/.exec(expr);
    if (!match) {
        return undefined;
    }
    const [, kind, eventName] = match;
    if (kind === 'Element') {
        return `HTMLElementEventMap['${eventName}']`;
    }
    if (kind === 'Body') {
        return `WindowEventMap['${eventName}']`;
    }
    return `HTMLBodyElementEventMap['${eventName}']`;
}

/**
 * {@attach xxx}   --->    [Symbol()]: xxx
 */
function handleAttachTag(tag, element) {
    const transformation = [...getLeadingCommentTransformation(tag), '[Symbol("@attach")]'];
    const value = [
        [tag.expression.start, tag.expression.end],
        ...getTrailingCommentTransformation(tag)
    ];
    // element.addAttachment(attr);
    if (element instanceof InlineComponent) {
        element.addProp(transformation, value);
    }
    else {
        element.addAttribute(transformation, value);
    }
}

function toPosixPath(value) {
    return value.replace(/\\/g, '/');
}
function isWithinDirectory(filePath, directoryPath) {
    const relative = path__default.relative(path__default.resolve(directoryPath), path__default.resolve(filePath));
    return relative === '' || (!relative.startsWith('..') && !path__default.isAbsolute(relative));
}
function splitImportSpecifier(specifier) {
    const queryIndex = specifier.indexOf('?');
    const hashIndex = specifier.indexOf('#');
    const cutIndex = queryIndex === -1
        ? hashIndex
        : hashIndex === -1
            ? queryIndex
            : Math.min(queryIndex, hashIndex);
    if (cutIndex === -1) {
        return { pathPart: specifier, suffix: '' };
    }
    return {
        pathPart: specifier.slice(0, cutIndex),
        suffix: specifier.slice(cutIndex)
    };
}
function getExternalImportRewrite(specifier, options) {
    const sourceDir = path__default.dirname(options.sourcePath);
    const generatedDir = path__default.dirname(options.generatedPath);
    const { pathPart, suffix } = splitImportSpecifier(specifier);
    if (!pathPart.startsWith('../')) {
        return null;
    }
    const targetPath = path__default.resolve(sourceDir, pathPart);
    if (isWithinDirectory(targetPath, options.workspacePath)) {
        return null;
    }
    const rewrittenRelative = toPosixPath(path__default.relative(generatedDir, targetPath));
    const rewritten = `${rewrittenRelative}${suffix}`;
    if (rewritten === specifier) {
        return null;
    }
    return {
        rewritten,
        insertedPrefix: rewrittenRelative.slice(0, rewrittenRelative.length - pathPart.length)
    };
}
function getImportTypeSpecifierLiteral(ts_impl, node) {
    const argument = node.argument;
    if (ts_impl.isLiteralTypeNode(argument) && ts_impl.isStringLiteralLike(argument.literal)) {
        return argument.literal;
    }
    return undefined;
}
function rewriteImportTypesInNode(ts_impl, node, applyImportRewrite) {
    if (ts_impl.isImportTypeNode(node)) {
        const specifier = getImportTypeSpecifierLiteral(ts_impl, node);
        if (specifier) {
            applyImportRewrite(specifier);
        }
    }
    ts_impl.forEachChild(node, (child) => rewriteImportTypesInNode(ts_impl, child, applyImportRewrite));
}
function rewriteExternalImportsInNode(ts_impl, node, options, on_rewrite) {
    const applyImportRewrite = (module_specifier) => {
        const rewrite = getExternalImportRewrite(module_specifier.text, options);
        if (rewrite) {
            on_rewrite(module_specifier, rewrite);
        }
    };
    if (ts_impl.isImportDeclaration(node) || ts_impl.isExportDeclaration(node)) {
        if (node.moduleSpecifier && ts_impl.isStringLiteralLike(node.moduleSpecifier)) {
            applyImportRewrite(node.moduleSpecifier);
        }
    }
    else if (ts_impl.isCallExpression(node)) {
        const firstArg = node.arguments[0];
        if (firstArg && ts_impl.isStringLiteralLike(firstArg)) {
            const isDynamicImport = node.expression.kind === ts_impl.SyntaxKind.ImportKeyword;
            const isRequireCall = ts_impl.isIdentifier(node.expression) && node.expression.text === 'require';
            if (isDynamicImport || isRequireCall) {
                applyImportRewrite(firstArg);
            }
        }
    }
    else if (ts_impl.isImportTypeNode(node)) {
        const specifier = getImportTypeSpecifierLiteral(ts_impl, node);
        if (specifier) {
            applyImportRewrite(specifier);
        }
    }
    const jsDoc = node.jsDoc;
    if (jsDoc) {
        for (const doc of jsDoc) {
            rewriteImportTypesInNode(ts_impl, doc, applyImportRewrite);
        }
    }
}
function forEachExternalImportRewrite(ts_impl, source, options, on_rewrite) {
    const visit = (node) => {
        rewriteExternalImportsInNode(ts_impl, node, options, on_rewrite);
        ts_impl.forEachChild(node, visit);
    };
    ts_impl.forEachChild(source, visit);
}

/**
 * Walks the HTMLx part of the Svelte component
 * and converts it to JSX
 */
function convertHtmlxToJsx(ts, str, ast, tags, options = { svelte5Plus: false }) {
    var _a, _b;
    options.typingsNamespace = options.typingsNamespace || 'svelteHTML';
    const preserveAttributeCase = options.namespace === 'foreign';
    const emitJsDoc = (_a = options.emitJsDoc) !== null && _a !== void 0 ? _a : false;
    const isTsFile = (_b = options.isTsFile) !== null && _b !== void 0 ? _b : false;
    const rootSnippets = [];
    let element;
    const pendingSnippetHoistCheck = new Set();
    let elementBeforeSnippet = [];
    let uses$$props = false;
    let uses$$restProps = false;
    let uses$$slots = false;
    let usesAccessors = !!options.accessors;
    let isRunes = false;
    const componentDocumentation = new ComponentDocumentation();
    //track if we are in a declaration scope
    const isDeclaration = { value: false };
    //track $store variables since we are only supposed to give top level scopes special treatment, and users can declare $blah variables at higher scopes
    //which prevents us just changing all instances of Identity that start with $
    const scopeStack = new ScopeStack();
    const stores = new Stores(scopeStack, isDeclaration);
    const scripts = new Scripts(ast);
    const handleSvelteOptions = (node) => {
        for (let i = 0; i < node.attributes.length; i++) {
            const optionName = node.attributes[i].name;
            const optionValue = node.attributes[i].value;
            switch (optionName) {
                case 'accessors':
                    if (Array.isArray(optionValue)) {
                        if (optionValue[0].type === 'MustacheTag') {
                            usesAccessors = optionValue[0].expression.value;
                        }
                    }
                    else {
                        usesAccessors = true;
                    }
                    break;
                case 'runes':
                    if (Array.isArray(optionValue)) {
                        if (optionValue[0].type === 'MustacheTag') {
                            isRunes = optionValue[0].expression.value;
                        }
                    }
                    else {
                        isRunes = true;
                    }
                    break;
            }
        }
    };
    const handleIdentifier = (node) => {
        // Can happen in loose parsing mode, e.g. code is currently `{a.}`
        if (node.name === '$$props') {
            uses$$props = true;
            return;
        }
        if (node.name === '$$restProps') {
            uses$$restProps = true;
            return;
        }
        if (node.name === '$$slots') {
            uses$$slots = true;
            return;
        }
    };
    const handleStyleTag = (node) => {
        str.remove(node.start, node.end);
    };
    const rewriteImportSpecifier = (importSpecifier) => {
        var _a;
        if (!options.rewriteExternalImports) {
            return importSpecifier;
        }
        const rewrite = getExternalImportRewrite(importSpecifier, options.rewriteExternalImports);
        return (_a = rewrite === null || rewrite === void 0 ? void 0 : rewrite.rewritten) !== null && _a !== void 0 ? _a : importSpecifier;
    };
    const rewriteImportsInComment = (comment) => {
        if (!options.rewriteExternalImports) {
            return;
        }
        const original = str.original.slice(comment.start, comment.end);
        const rewritten = original.replace(/import\(\s*(['"])([^'"]+)\1\s*\)/g, (fullMatch, quote, importSpecifier) => {
            const specifier = rewriteImportSpecifier(importSpecifier);
            return specifier === importSpecifier
                ? fullMatch
                : `import(${quote}${specifier}${quote})`;
        });
        if (rewritten !== original) {
            str.overwrite(comment.start, comment.end, rewritten);
        }
    };
    const rewriteNodeCommentImports = (node) => {
        var _a, _b, _c;
        if (!options.rewriteExternalImports) {
            return;
        }
        const nodeWithcomments = node;
        for (const comment of (_a = nodeWithcomments.leadingComments) !== null && _a !== void 0 ? _a : []) {
            rewriteImportsInComment(comment);
        }
        for (const comment of (_b = nodeWithcomments.trailingComments) !== null && _b !== void 0 ? _b : []) {
            rewriteImportsInComment(comment);
        }
        for (const comment of (_c = nodeWithcomments.innerComments) !== null && _c !== void 0 ? _c : []) {
            rewriteImportsInComment(comment);
        }
    };
    const slotHandler = new SlotHandler(str.original);
    let templateScope = new TemplateScope();
    const handleComponentLet = (component) => {
        templateScope = templateScope.child();
        const lets = slotHandler.getSlotConsumerOfComponent(component);
        for (const { letNode, slotName } of lets) {
            handleScopeAndResolveLetVarForSlot({
                letNode,
                slotName,
                slotHandler,
                templateScope,
                component
            });
        }
    };
    const handleScopeAndResolveForSlotInner = (identifierDef, initExpression, owner) => {
        handleScopeAndResolveForSlot({
            identifierDef,
            initExpression,
            slotHandler,
            templateScope,
            owner
        });
    };
    const eventHandler = new EventHandler();
    const path = [];
    walk(ast, {
        enter: (estreeTypedNode, estreeTypedParent, prop) => {
            var _a;
            const node = estreeTypedNode;
            const parent = estreeTypedParent;
            path.push(node);
            if (prop == 'params' &&
                (parent.type == 'FunctionDeclaration' || parent.type == 'ArrowFunctionExpression')) {
                isDeclaration.value = true;
            }
            if (prop == 'id' && parent.type == 'VariableDeclarator') {
                isDeclaration.value = true;
            }
            try {
                rewriteNodeCommentImports(node);
                switch (node.type) {
                    case 'Identifier':
                        handleIdentifier(node);
                        stores.handleIdentifier(node, parent, prop);
                        eventHandler.handleIdentifier(node, parent, prop);
                        break;
                    case 'ImportExpression': {
                        const source = node.source;
                        if (options.rewriteExternalImports &&
                            (source === null || source === void 0 ? void 0 : source.type) === 'Literal' &&
                            typeof source.value === 'string') {
                            const rewrite = getExternalImportRewrite(source.value, options.rewriteExternalImports);
                            if (rewrite) {
                                str.overwrite(source.start + 1, source.end - 1, rewrite.rewritten);
                            }
                        }
                        break;
                    }
                    case 'IfBlock':
                        handleIf(str, node);
                        break;
                    case 'EachBlock':
                        templateScope = templateScope.child();
                        if (node.context) {
                            handleScopeAndResolveForSlotInner(node.context, node.expression, node);
                        }
                        handleEach(str, node, options.spanMapGenerator);
                        break;
                    case 'ElseBlock':
                        handleElse(str, node, parent);
                        break;
                    case 'KeyBlock':
                        handleKey(str, node);
                        break;
                    case 'BlockStatement':
                    case 'FunctionDeclaration':
                    case 'ArrowFunctionExpression':
                        scopeStack.push();
                        break;
                    case 'SnippetBlock':
                        scopeStack.push();
                        const parentComponent = (element instanceof InlineComponent &&
                            estreeTypedParent.type === 'InlineComponent') ||
                            (element instanceof Element && element.tagName === 'svelte:boundary')
                            ? element
                            : undefined;
                        elementBeforeSnippet.push(element);
                        element = undefined;
                        handleSnippet(str, node, options.spanMapGenerator, parentComponent, emitJsDoc, isTsFile);
                        if (parent === ast) {
                            // root snippet -> move to instance script or possibly even module script
                            const result = analyze({
                                type: 'FunctionDeclaration',
                                start: -1,
                                end: -1,
                                id: node.expression,
                                params: (_a = node.parameters) !== null && _a !== void 0 ? _a : [],
                                body: {
                                    type: 'BlockStatement',
                                    start: -1,
                                    end: -1,
                                    body: node.children // wrong AST, but periscopic doesn't care
                                }
                            });
                            for (const name of collectSnippetComponentGlobals(node.children)) {
                                if (!result.globals.has(name)) {
                                    result.globals.set(name, { name });
                                }
                            }
                            rootSnippets.push([
                                node.start,
                                node.end,
                                result.globals,
                                node.expression.name
                            ]);
                        }
                        else {
                            pendingSnippetHoistCheck.add(parent);
                        }
                        break;
                    case 'MustacheTag':
                        handleMustacheTag(str, node, parent);
                        break;
                    case 'RawMustacheTag':
                        scripts.checkIfContainsScriptTag(node);
                        handleRawHtml(str, node);
                        break;
                    case 'DebugTag':
                        handleDebug(str, node);
                        break;
                    case 'ConstTag':
                        handleConstTag(str, node);
                        break;
                    case 'DeclarationTag':
                        handleDeclarationTag(str, node);
                        break;
                    case 'RenderTag':
                        handleRenderTag(str, node);
                        break;
                    case 'AttachTag':
                        handleLeadingStartComment(str, node, ast);
                        handleTrailingEndComment(str, node, parent, ast);
                        handleAttachTag(node, element);
                        break;
                    case 'InlineComponent':
                        if (element) {
                            element.child = new InlineComponent(str, node, options.spanMapGenerator, element);
                            element = element.child;
                        }
                        else {
                            element = new InlineComponent(str, node, options.spanMapGenerator);
                        }
                        if (options.svelte5Plus) {
                            handleImplicitChildren(node, element);
                        }
                        handleComponentLet(node);
                        break;
                    case 'Element':
                    case 'Options':
                    case 'Window':
                    case 'Head':
                    case 'Title':
                    case 'Document':
                    case 'Body':
                    case 'SvelteBoundary':
                    case 'Slot':
                    case 'SlotTemplate':
                        if (node.type === 'Element') {
                            scripts.checkIfElementIsScriptTag(node, parent);
                        }
                        else if (node.type === 'Options') {
                            handleSvelteOptions(node);
                        }
                        else if (node.type === 'Slot') {
                            slotHandler.handleSlot(node, templateScope);
                        }
                        if (node.name === '!DOCTYPE') {
                            str.remove(node.start, node.end);
                        }
                        else {
                            if (element) {
                                element.child = new Element(str, node, options.typingsNamespace, options.spanMapGenerator, element);
                                element = element.child;
                            }
                            else {
                                element = new Element(str, node, options.typingsNamespace, options.spanMapGenerator);
                            }
                        }
                        break;
                    case 'Comment':
                        componentDocumentation.handleComment(node);
                        handleComment(str, node, options.spanMapGenerator);
                        break;
                    case 'Binding':
                        handleLeadingStartComment(str, node, ast);
                        handleTrailingEndComment(str, node, parent, ast);
                        handleBinding(str, node, parent, element, options.typingsNamespace === 'svelteHTML', options.svelte5Plus, emitJsDoc, isTsFile, options.spanMapGenerator);
                        break;
                    case 'Class':
                        handleClassDirective(str, node, element);
                        break;
                    case 'StyleDirective':
                        handleStyleDirective(str, node, element);
                        break;
                    case 'Action':
                        handleLeadingStartComment(str, node, ast);
                        handleTrailingEndComment(str, node, parent, ast);
                        stores.handleDirective(node, str);
                        handleActionDirective(node, element);
                        break;
                    case 'Transition':
                        handleLeadingStartComment(str, node, ast);
                        handleTrailingEndComment(str, node, parent, ast);
                        stores.handleDirective(node, str);
                        handleTransitionDirective(str, node, element, options.spanMapGenerator);
                        break;
                    case 'Animation':
                        handleLeadingStartComment(str, node, ast);
                        handleTrailingEndComment(str, node, parent, ast);
                        stores.handleDirective(node, str);
                        handleAnimateDirective(str, node, element, options.spanMapGenerator);
                        break;
                    case 'Attribute':
                        handleLeadingStartComment(str, node, ast);
                        handleTrailingEndComment(str, node, parent, ast);
                        handleAttribute(str, node, parent, preserveAttributeCase, options.svelte5Plus, element, options.spanMapGenerator);
                        break;
                    case 'Spread':
                        handleLeadingStartComment(str, node, ast);
                        handleTrailingEndComment(str, node, parent, ast);
                        handleSpread(node, element);
                        break;
                    case 'EventHandler':
                        handleLeadingStartComment(str, node, ast);
                        handleTrailingEndComment(str, node, parent, ast);
                        eventHandler.handleEventHandler(node, parent);
                        handleEventHandler(str, node, element, options.spanMapGenerator);
                        break;
                    case 'Let':
                        handleLeadingStartComment(str, node, ast);
                        handleTrailingEndComment(str, node, parent, ast);
                        handleLet(str, node, parent, preserveAttributeCase, options.svelte5Plus, element);
                        break;
                    case 'Text':
                        handleText(str, node, parent);
                        break;
                    case 'Style':
                        handleStyleTag(node);
                        break;
                    case 'VariableDeclarator':
                        isDeclaration.value = true;
                        break;
                    case 'AwaitBlock':
                        templateScope = templateScope.child();
                        if (node.value) {
                            handleScopeAndResolveForSlotInner(node.value, node.expression, node.then);
                        }
                        if (node.error) {
                            handleScopeAndResolveForSlotInner(node.error, node.expression, node.catch);
                        }
                        break;
                    case 'AwaitExpression':
                        isRunes || (isRunes = path.every(({ type }) => type !== 'ArrowFunctionExpression' &&
                            type !== 'FunctionExpression' &&
                            type !== 'FunctionDeclaration'));
                }
            }
            catch (e) {
                console.error('Error walking node ', node, e);
                throw e;
            }
        },
        leave: (estreeTypedNode, estreeTypedParent, prop) => {
            const node = estreeTypedNode;
            const parent = estreeTypedParent;
            path.pop();
            if (prop == 'params' &&
                (parent.type == 'FunctionDeclaration' || parent.type == 'ArrowFunctionExpression')) {
                isDeclaration.value = false;
            }
            if (prop == 'id' && parent.type == 'VariableDeclarator') {
                isDeclaration.value = false;
            }
            const onTemplateScopeLeave = () => {
                templateScope = templateScope.parent;
            };
            try {
                switch (node.type) {
                    case 'BlockStatement':
                    case 'FunctionDeclaration':
                    case 'ArrowFunctionExpression':
                        scopeStack.pop();
                        break;
                    case 'SnippetBlock':
                        scopeStack.pop();
                        element = elementBeforeSnippet.pop();
                        break;
                    case 'EachBlock':
                        onTemplateScopeLeave();
                        break;
                    case 'AwaitBlock':
                        onTemplateScopeLeave();
                        handleAwait(str, node, options.spanMapGenerator);
                        break;
                    case 'InlineComponent':
                    case 'Element':
                    case 'Options':
                    case 'Window':
                    case 'Head':
                    case 'Title':
                    case 'Body':
                    case 'SvelteBoundary':
                    case 'Document':
                    case 'Slot':
                    case 'SlotTemplate':
                        if (node.type === 'InlineComponent') {
                            onTemplateScopeLeave();
                        }
                        if (node.name !== '!DOCTYPE') {
                            element.performTransformation();
                            element = element.parent;
                        }
                        break;
                }
            }
            catch (e) {
                console.error('Error leaving node ', node);
                throw e;
            }
        }
    });
    // hoist inner snippets to top of containing element
    for (const node of pendingSnippetHoistCheck) {
        hoistSnippetBlock(str, node);
    }
    // resolve scripts
    const { scriptTag, moduleScriptTag } = scripts.getTopLevelScriptTags();
    if (options.mode !== 'ts') {
        scripts.blankOtherScriptTags(str);
    }
    //resolve stores
    const resolvedStores = stores.getStoreNames();
    return {
        htmlAst: ast,
        moduleScriptTag,
        scriptTag,
        rootSnippets,
        slots: slotHandler.getSlotDef(),
        events: new ComponentEvents(ts, eventHandler, tags.some((tag) => { var _a; return (_a = tag.attributes) === null || _a === void 0 ? void 0 : _a.some((a) => a.name === 'strictEvents'); }), str),
        uses$$props,
        uses$$restProps,
        uses$$slots,
        componentDocumentation,
        resolvedStores,
        usesAccessors,
        isRunes
    };
}

/**
 * Returns the path to the global svelte2tsx files that should be included in the project.
 * Creates a hidden folder in the user's node_modules if `hiddenFolderPath` is provided.
 */
function get_global_types(tsSystem, isSvelte3, sveltePath, typesPath, hiddenFolderPath) {
    let svelteHtmlPath = isSvelte3 ? undefined : join(sveltePath, 'svelte-html.d.ts');
    svelteHtmlPath =
        svelteHtmlPath && tsSystem.fileExists(svelteHtmlPath) ? svelteHtmlPath : undefined;
    let svelteTsxFiles;
    if (isSvelte3) {
        svelteTsxFiles = ['./svelte-shims.d.ts', './svelte-jsx.d.ts', './svelte-native-jsx.d.ts'];
    }
    else {
        svelteTsxFiles = ['./svelte-shims-v4.d.ts', './svelte-native-jsx.d.ts'];
        if (!svelteHtmlPath) {
            svelteTsxFiles.push('./svelte-jsx-v4.d.ts');
        }
    }
    svelteTsxFiles = svelteTsxFiles.map((f) => tsSystem.resolvePath(resolve(typesPath, f)));
    if (hiddenFolderPath) {
        try {
            // IDE context - the `import('svelte')` statements inside the d.ts files will load the Svelte version of
            // the extension, which can cause all sorts of problems. Therefore put the files into a hidden folder in
            // the user's node_modules, preferably next to the Svelte package.
            let path = dirname(sveltePath);
            if (!tsSystem.directoryExists(resolve(path, 'node_modules'))) {
                path = hiddenFolderPath;
                while (path && !tsSystem.directoryExists(resolve(path, 'node_modules'))) {
                    const parent = dirname(path);
                    if (path === parent) {
                        path = '';
                        break;
                    }
                    path = parent;
                }
            }
            if (path) {
                const hiddenPath = resolve(path, 'node_modules/.svelte2tsx-language-server-files');
                const newFiles = [];
                for (const f of svelteTsxFiles) {
                    const hiddenFile = resolve(hiddenPath, basename(f));
                    const existing = tsSystem.readFile(hiddenFile);
                    const toWrite = tsSystem.readFile(f);
                    if (!toWrite) {
                        throw new Error(`Could not read file: ${f}`);
                    }
                    if (existing !== toWrite) {
                        tsSystem.writeFile(hiddenFile, toWrite);
                        // TS doesn't throw an error if the file wasn't written
                        if (!tsSystem.fileExists(hiddenFile)) {
                            throw new Error(`Could not write file: ${hiddenFile}`);
                        }
                    }
                    newFiles.push(hiddenFile);
                }
                svelteTsxFiles = newFiles;
            }
        }
        catch (e) { }
    }
    if (svelteHtmlPath) {
        svelteTsxFiles.push(tsSystem.resolvePath(resolve(typesPath, svelteHtmlPath)));
    }
    return svelteTsxFiles;
}

/**
 * Finds the top level const/let/function exports of a source file.
 */
function findExports(ts, source, isTsFile) {
    var _a, _b, _c, _d;
    const exports = new Map();
    // TODO handle indirect exports?
    for (const statement of source.statements) {
        if (ts.isFunctionDeclaration(statement) &&
            statement.name &&
            ((_b = (_a = ts.getModifiers(statement)) === null || _a === void 0 ? void 0 : _a[0]) === null || _b === void 0 ? void 0 : _b.kind) === ts.SyntaxKind.ExportKeyword) {
            // export function x ...
            exports.set(statement.name.text, {
                type: 'function',
                node: statement,
                hasTypeDefinition: hasTypedParameter(ts, statement, isTsFile)
            });
        }
        if (ts.isVariableStatement(statement) &&
            statement.declarationList.declarations.length === 1 &&
            ((_d = (_c = ts.getModifiers(statement)) === null || _c === void 0 ? void 0 : _c[0]) === null || _d === void 0 ? void 0 : _d.kind) === ts.SyntaxKind.ExportKeyword) {
            // export const x = ...
            const declaration = statement.declarationList.declarations[0];
            const hasTypeDefinition = !!declaration.type ||
                (!isTsFile && !!ts.getJSDocType(declaration)) ||
                (!isTsFile &&
                    ts.getJSDocTags(declaration).some((t) => t.tagName.text === 'satisfies')) ||
                (!!declaration.initializer && ts.isSatisfiesExpression(declaration.initializer));
            if (declaration.initializer &&
                (ts.isFunctionExpression(declaration.initializer) ||
                    ts.isArrowFunction(declaration.initializer) ||
                    (ts.isSatisfiesExpression(declaration.initializer) &&
                        ts.isParenthesizedExpression(declaration.initializer.expression) &&
                        (ts.isFunctionExpression(declaration.initializer.expression.expression) ||
                            ts.isArrowFunction(declaration.initializer.expression.expression))) ||
                    (ts.isParenthesizedExpression(declaration.initializer) &&
                        (ts.isFunctionExpression(declaration.initializer.expression) ||
                            ts.isArrowFunction(declaration.initializer.expression))))) {
                const node = ts.isSatisfiesExpression(declaration.initializer)
                    ? declaration.initializer.expression
                        .expression
                    : ts.isParenthesizedExpression(declaration.initializer)
                        ? declaration.initializer.expression
                        : declaration.initializer;
                exports.set(declaration.name.getText(), {
                    type: 'function',
                    node,
                    hasTypeDefinition: hasTypeDefinition || hasTypedParameter(ts, node, isTsFile)
                });
            }
            else if (ts.isIdentifier(declaration.name)) {
                // TODO support `export const { x, y } = ...` ?
                exports.set(declaration.name.getText(), {
                    type: 'var',
                    node: declaration,
                    hasTypeDefinition
                });
            }
        }
    }
    return exports;
}
function hasTypedParameter(ts, node, isTsFile) {
    var _a;
    return (!!((_a = node.parameters[0]) === null || _a === void 0 ? void 0 : _a.type) ||
        (!isTsFile &&
            (!!ts.getJSDocType(node) ||
                (node.parameters[0] && !!ts.getJSDocParameterTags(node.parameters[0]).length))));
}

const kitPageFiles = new Set(['+page', '+layout', '+page.server', '+layout.server', '+server']);
const kitTypeImportPathCache = new Map();
/**
 * Determines whether or not a given file is a SvelteKit-specific file (route file, hooks file, or params file)
 */
function isKitFile(fileName, options) {
    const basename = path__default.basename(fileName);
    return (isKitRouteFile(basename) ||
        isHooksFile(fileName, basename, options.serverHooksPath) ||
        isHooksFile(fileName, basename, options.clientHooksPath) ||
        isHooksFile(fileName, basename, options.universalHooksPath) ||
        isParamsFile(fileName, basename, options.paramsPath));
}
/**
 * Determines whether or not a given file is a SvelteKit-specific route file
 */
function isKitRouteFile(basename) {
    if (basename.includes('@')) {
        // +page@foo -> +page
        basename = basename.split('@')[0];
    }
    else {
        basename = basename.slice(0, -path__default.extname(basename).length);
    }
    return kitPageFiles.has(basename);
}
/**
 * Determines whether or not a given file is a SvelteKit +error.svelte file
 */
function isKitErrorFile(basename) {
    return basename.slice(0, -path__default.extname(basename).length) === '+error';
}
/**
 * Determines whether or not a given file is a SvelteKit-specific hooks file
 */
function isHooksFile(fileName, basename, hooksPath) {
    return (((basename === 'index.ts' || basename === 'index.js') &&
        fileName.slice(0, -basename.length - 1).endsWith(hooksPath)) ||
        fileName.slice(0, -path__default.extname(basename).length).endsWith(hooksPath));
}
/**
 * Determines whether or not a given file is a SvelteKit-specific params file
 */
function isParamsFile(fileName, basename, paramsPath) {
    return (fileName.slice(0, -basename.length - 1).endsWith(paramsPath) &&
        !basename.includes('.test') &&
        !basename.includes('.spec'));
}
function upsertKitFile(ts, fileName, kitFilesSettings, getSource, surround = (text) => text, rewriteExternalImports) {
    var _a, _b, _c, _d;
    let basename = path__default.basename(fileName);
    const result = (_d = (_c = (_b = (_a = upsertKitRouteFile(ts, basename, getSource, surround)) !== null && _a !== void 0 ? _a : upsertKitServerHooksFile(ts, fileName, basename, kitFilesSettings.serverHooksPath, getSource, surround)) !== null && _b !== void 0 ? _b : upsertKitClientHooksFile(ts, fileName, basename, kitFilesSettings.clientHooksPath, getSource, surround)) !== null && _c !== void 0 ? _c : upsertKitUniversalHooksFile(ts, fileName, basename, kitFilesSettings.universalHooksPath, getSource, surround)) !== null && _d !== void 0 ? _d : upsertKitParamsFile(ts, fileName, basename, kitFilesSettings.paramsPath, getSource, surround);
    if (!result) {
        return;
    }
    // construct generated text from internal text and addedCode array
    const { originalText, addedCode } = result;
    let pos = 0;
    let text = '';
    for (const added of addedCode) {
        text += originalText.slice(pos, added.originalPos) + added.inserted;
        pos = added.originalPos;
    }
    text += originalText.slice(pos);
    if (rewriteExternalImports) {
        const source = getSource();
        if (source) {
            const rewriteOptions = {
                sourcePath: fileName,
                generatedPath: rewriteExternalImports.generatedPath,
                workspacePath: rewriteExternalImports.workspacePath
            };
            applyExternalImportRewritesToAddedCode(ts, source, addedCode, rewriteOptions);
            let rewritePos = 0;
            text = '';
            for (const added of addedCode) {
                text += originalText.slice(rewritePos, added.originalPos) + added.inserted;
                rewritePos = added.originalPos;
            }
            text += originalText.slice(rewritePos);
        }
    }
    return { text, addedCode };
}
function getKitTypeImportPath(ts, fileName) {
    var _a;
    const cachedPath = kitTypeImportPathCache.get(fileName);
    if (cachedPath) {
        return cachedPath;
    }
    let importPath = '@sveltejs/kit';
    try {
        const packageJsonPath = (_a = ts.resolveModuleName('@sveltejs/kit/package.json', fileName, { moduleResolution: ts.ModuleResolutionKind.NodeJs, resolveJsonModule: true }, ts.sys).resolvedModule) === null || _a === void 0 ? void 0 : _a.resolvedFileName;
        const packageJson = packageJsonPath && ts.sys.readFile(packageJsonPath);
        const version = packageJson && JSON.parse(packageJson).version;
        if (Number.parseInt(version, 10) >= 3) {
            importPath = '@sveltejs/kit/hooks';
        }
    }
    catch (_b) {
        // Fall back to the pre-v3 import if Kit cannot be resolved or its package.json is invalid.
    }
    kitTypeImportPathCache.set(fileName, importPath);
    return importPath;
}
function applyExternalImportRewritesToAddedCode(ts_impl, source, addedCode, rewriteOptions) {
    forEachExternalImportRewrite(ts_impl, source, rewriteOptions, (module_specifier, rewrite) => {
        if (!rewrite.insertedPrefix) {
            return;
        }
        insertCode(addedCode, module_specifier.getStart(source) + 1, rewrite.insertedPrefix);
    });
}
function upsertKitRouteFile(ts, basename, getSource, surround) {
    if (!isKitRouteFile(basename))
        return;
    const source = getSource();
    if (!source)
        return;
    const addedCode = [];
    const insert = (pos, inserted) => {
        insertCode(addedCode, pos, inserted);
    };
    const isTsFile = basename.endsWith('.ts');
    const exports = findExports(ts, source, isTsFile);
    // add type to load function if not explicitly typed
    const load = exports.get('load');
    if ((load === null || load === void 0 ? void 0 : load.type) === 'function' && load.node.parameters.length === 1 && !load.hasTypeDefinition) {
        const load_type = `import('./$types.js').${basename.includes('layout') ? 'Layout' : 'Page'}${basename.includes('server') ? 'Server' : ''}Load`;
        if (isTsFile) {
            const pos = load.node.parameters[0].getEnd();
            const inserted = surround(`: ${load_type}Event`);
            insert(pos, inserted);
        }
        else {
            addJsDocParamToFunction(surround, insert, ts, load.node, `${load_type}Event`);
        }
    }
    else if ((load === null || load === void 0 ? void 0 : load.type) === 'var' && !load.hasTypeDefinition) {
        const load_type = `import('./$types.js').${basename.includes('layout') ? 'Layout' : 'Page'}${basename.includes('server') ? 'Server' : ''}Load`;
        if (isTsFile) {
            // "const load = ..." will be transformed into
            // "const load = (...) satisfies PageLoad"
            insert(load.node.initializer.getStart(), surround('('));
            insert(load.node.initializer.getEnd(), surround(`) satisfies ${load_type}`));
        }
        else {
            addJsDocSatisfiesToVariable(surround, insert, load.node, load_type);
        }
    }
    // add type to entries function if not explicitly typed
    const entries = exports.get('entries');
    if ((entries === null || entries === void 0 ? void 0 : entries.type) === 'function' &&
        entries.node.parameters.length === 0 &&
        !entries.hasTypeDefinition &&
        !basename.includes('layout')) {
        if (isTsFile && !entries.node.type && entries.node.body) {
            const returnPos = ts.isArrowFunction(entries.node)
                ? entries.node.equalsGreaterThanToken.getStart()
                : entries.node.body.getStart();
            const returnInsertion = surround(`: ReturnType<import('./$types.js').EntryGenerator> `);
            insert(returnPos, returnInsertion);
        }
        else if (!isTsFile) {
            addJsDocTypeToFunction(surround, insert, entries.node, `import('./$types.js').EntryGenerator`);
        }
    }
    // add type to actions variable if not explicitly typed
    const actions = exports.get('actions');
    if ((actions === null || actions === void 0 ? void 0 : actions.type) === 'var' && !actions.hasTypeDefinition && actions.node.initializer) {
        if (isTsFile) {
            const pos = actions.node.initializer.getEnd();
            const inserted = surround(` satisfies import('./$types.js').Actions`);
            insert(pos, inserted);
        }
        else {
            addJsDocSatisfiesToVariable(surround, insert, actions.node, `import('./$types.js').Actions`);
        }
    }
    addTypeToVariable(exports, surround, insert, isTsFile, 'prerender', `boolean | 'auto'`);
    addTypeToVariable(exports, surround, insert, isTsFile, 'trailingSlash', `'never' | 'always' | 'ignore'`);
    addTypeToVariable(exports, surround, insert, isTsFile, 'ssr', `boolean`);
    addTypeToVariable(exports, surround, insert, isTsFile, 'csr', `boolean`);
    // add types to GET/PUT/POST/PATCH/DELETE/OPTIONS/HEAD/QUERY if not explicitly typed
    const insertApiMethod = (name) => {
        addTypeToFunction(ts, exports, surround, insert, isTsFile, name, `import('./$types.js').RequestEvent`, `Response | Promise<Response>`, `Promise<Response>`);
    };
    insertApiMethod('GET');
    insertApiMethod('PUT');
    insertApiMethod('POST');
    insertApiMethod('PATCH');
    insertApiMethod('DELETE');
    insertApiMethod('OPTIONS');
    insertApiMethod('HEAD');
    insertApiMethod('QUERY');
    insertApiMethod('fallback');
    return { addedCode, originalText: source.getFullText() };
}
function upsertKitParamsFile(ts, fileName, basename, paramsPath, getSource, surround) {
    if (!isParamsFile(fileName, basename, paramsPath)) {
        return;
    }
    const source = getSource();
    if (!source)
        return;
    const addedCode = [];
    const insert = (pos, inserted) => {
        insertCode(addedCode, pos, inserted);
    };
    const isTsFile = basename.endsWith('.ts');
    const exports = findExports(ts, source, isTsFile);
    addTypeToFunction(ts, exports, surround, insert, isTsFile, 'match', 'string', 'boolean');
    return { addedCode, originalText: source.getFullText() };
}
function upsertKitClientHooksFile(ts, fileName, basename, clientHooksPath, getSource, surround) {
    if (!isHooksFile(fileName, basename, clientHooksPath)) {
        return;
    }
    const kitTypeImportPath = getKitTypeImportPath(ts, fileName);
    const source = getSource();
    if (!source)
        return;
    const addedCode = [];
    const insert = (pos, inserted) => {
        insertCode(addedCode, pos, inserted);
    };
    const isTsFile = basename.endsWith('.ts');
    const exports = findExports(ts, source, isTsFile);
    addTypeToFunction(ts, exports, surround, insert, isTsFile, 'handleError', `import('${kitTypeImportPath}').HandleClientError`);
    return { addedCode, originalText: source.getFullText() };
}
function upsertKitServerHooksFile(ts, fileName, basename, serverHooksPath, getSource, surround) {
    if (!isHooksFile(fileName, basename, serverHooksPath)) {
        return;
    }
    const kitTypeImportPath = getKitTypeImportPath(ts, fileName);
    const source = getSource();
    if (!source)
        return;
    const addedCode = [];
    const insert = (pos, inserted) => {
        insertCode(addedCode, pos, inserted);
    };
    const isTsFile = basename.endsWith('.ts');
    const exports = findExports(ts, source, isTsFile);
    const addType = (name, type) => {
        addTypeToFunction(ts, exports, surround, insert, isTsFile, name, type);
    };
    addType('handleError', `import('${kitTypeImportPath}').HandleServerError`);
    addType('handle', `import('${kitTypeImportPath}').Handle`);
    addType('handleFetch', `import('${kitTypeImportPath}').HandleFetch`);
    return { addedCode, originalText: source.getFullText() };
}
function upsertKitUniversalHooksFile(ts, fileName, basename, universalHooksPath, getSource, surround) {
    if (!isHooksFile(fileName, basename, universalHooksPath)) {
        return;
    }
    const kitTypeImportPath = getKitTypeImportPath(ts, fileName);
    const source = getSource();
    if (!source)
        return;
    const addedCode = [];
    const insert = (pos, inserted) => {
        insertCode(addedCode, pos, inserted);
    };
    const isTsFile = basename.endsWith('.ts');
    const exports = findExports(ts, source, isTsFile);
    addTypeToFunction(ts, exports, surround, insert, isTsFile, 'reroute', `import('${kitTypeImportPath}').Reroute`);
    return { addedCode, originalText: source.getFullText() };
}
function addTypeToVariable(exports, surround, insert, isTsFile, name, type) {
    const variable = exports.get(name);
    if ((variable === null || variable === void 0 ? void 0 : variable.type) === 'var' && !variable.hasTypeDefinition && variable.node.initializer) {
        if (isTsFile) {
            const pos = variable.node.name.getEnd();
            const inserted = surround(` : ${type}`);
            insert(pos, inserted);
        }
        else {
            addJsDocTypeToVariable(surround, insert, variable.node, type);
        }
    }
}
function addTypeToFunction(ts, exports, surround, insert, isTsFile, name, type, returnType, asyncReturnType) {
    var _a, _b;
    const fn = exports.get(name);
    if ((fn === null || fn === void 0 ? void 0 : fn.type) === 'function' && fn.node.parameters.length === 1 && !fn.hasTypeDefinition) {
        if (isTsFile) {
            const paramPos = fn.node.parameters[0].getEnd();
            const paramInsertion = surround(!returnType ? `: Parameters<${type}>[0]` : `: ${type}`);
            insert(paramPos, paramInsertion);
            if (!fn.node.type && fn.node.body) {
                const isAsync = (_b = (_a = fn.node.modifiers) === null || _a === void 0 ? void 0 : _a.some((m) => m.kind === ts.SyntaxKind.AsyncKeyword)) !== null && _b !== void 0 ? _b : false;
                const effectiveReturnType = isAsync && asyncReturnType ? asyncReturnType : returnType;
                const returnPos = ts.isArrowFunction(fn.node)
                    ? fn.node.equalsGreaterThanToken.getStart()
                    : fn.node.body.getStart();
                const returnInsertion = surround(!effectiveReturnType ? `: ReturnType<${type}> ` : `: ${effectiveReturnType} `);
                insert(returnPos, returnInsertion);
            }
        }
        else {
            const jsdoc_type = returnType === undefined ? type : `(arg0: ${type}) => ${returnType}`;
            addJsDocTypeToFunction(surround, insert, fn.node, jsdoc_type);
        }
    }
}
function addJsDocTypeToVariable(surround, insert, node, type) {
    if (!node.initializer) {
        return;
    }
    insert(node.initializer.getStart(), surround(`/** @type {${type}} */ (`));
    insert(node.initializer.getEnd(), surround(`)`));
}
function addJsDocSatisfiesToVariable(surround, insert, node, type) {
    if (!node.initializer) {
        return;
    }
    insert(node.initializer.getStart(), surround(`/** @satisfies {${type}} */ (`));
    insert(node.initializer.getEnd(), surround(`)`));
}
function addJsDocTypeToFunction(surround, insert, node, type) {
    insert(node.getStart(), surround(`/** @type {${type}} */ `));
}
function addJsDocParamToFunction(surround, insert, ts, node, type) {
    const parameter = node.parameters[0];
    if (!parameter) {
        return;
    }
    const parameter_name = ts.isIdentifier(parameter.name) ? parameter.name.text : 'arg0';
    insert(node.getStart(), surround(`/** @param {${type}} ${parameter_name} */ `));
}
function insertCode(addedCode, pos, inserted) {
    var _a, _b, _c, _d;
    const insertionIdx = addedCode.findIndex((c) => c.originalPos > pos);
    if (insertionIdx >= 0) {
        for (let i = insertionIdx; i < addedCode.length; i++) {
            addedCode[i].generatedPos += inserted.length;
            addedCode[i].total += inserted.length;
        }
        const prevTotal = (_b = (_a = addedCode[insertionIdx - 1]) === null || _a === void 0 ? void 0 : _a.total) !== null && _b !== void 0 ? _b : 0;
        addedCode.splice(insertionIdx, 0, {
            generatedPos: pos + prevTotal,
            originalPos: pos,
            length: inserted.length,
            inserted,
            total: prevTotal + inserted.length
        });
    }
    else {
        const prevTotal = (_d = (_c = addedCode[addedCode.length - 1]) === null || _c === void 0 ? void 0 : _c.total) !== null && _d !== void 0 ? _d : 0;
        addedCode.push({
            generatedPos: pos + prevTotal,
            originalPos: pos,
            length: inserted.length,
            inserted,
            total: prevTotal + inserted.length
        });
    }
}
function toVirtualPos(pos, addedCode) {
    let total = 0;
    for (const added of addedCode) {
        if (pos < added.originalPos)
            break;
        total += added.length;
    }
    return pos + total;
}
function toOriginalPos(pos, addedCode) {
    let total = 0;
    let idx = 0;
    for (; idx < addedCode.length; idx++) {
        const added = addedCode[idx];
        if (pos < added.generatedPos)
            break;
        total += added.length;
    }
    if (idx > 0) {
        const prev = addedCode[idx - 1];
        // If pos is in the middle of an added range, return the start of the addition
        if (pos > prev.generatedPos && pos < prev.generatedPos + prev.length) {
            return { pos: prev.originalPos, inGenerated: true };
        }
    }
    return { pos: pos - total, inGenerated: false };
}

function parseTemplateOnly(svelte, options) {
    const { htmlxAst } = parseHtmlx(svelte, options.parse, options);
    return {
        htmlxAst
    };
}

/**
 * ## Internal, do not use! This is subject to change at any time.
 *
 * Implementation notice: If one of the methods use a TypeScript function which is not from the
 * static top level `ts` namespace, it must be passed as a parameter.
 */
const internalHelpers = {
    isKitFile,
    isKitRouteFile,
    isHooksFile,
    isParamsFile,
    upsertKitFile,
    toVirtualPos,
    toOriginalPos,
    findExports,
    get_global_types,
    parseTemplateOnly,
    extractScriptTags,
    renderName: '$$render'
};

/**
 * A component class name suffix is necessary to prevent class name clashes
 * like reported in https://github.com/sveltejs/language-tools/issues/294
 */
const COMPONENT_SUFFIX = '__SvelteComponent_';
/**
 * Global/ambient type names referenced directly by `addComponentExport`'s own generated code
 * (which is appended after scanning `str`). If a component's filename maps to one of these,
 * the suffix is kept so the generated `type <Name>` doesn't shadow them.
 */
const RESERVED_COMPONENT_NAMES = new Set([
    'Record',
    'ReturnType',
    'InstanceType',
    'Awaited',
    'CustomEvent',
    'HTMLElementEventMap',
    'WindowEventMap',
    'HTMLBodyElementEventMap',
    'SvelteComponent',
    'SvelteComponentTyped'
]);
/**
 * Marks the declaration of the default export, so that go to definition of a default import
 * lands at the start of the file. In declaration mode, it places the diagnostics of the declaration
 * (e.g. TS4094) there; it's an atom, so declaration maps don't use it.
 */
function defaultExportAnchor(spanMapGenerator, text) {
    return mapGenerated(spanMapGenerator, text, [0, 0], SpanMapFeature.Definition);
}
/** ` ClassName`, if there is a class name */
function classNameOf(spanMapGenerator, name) {
    return name ? ` ${defaultExportAnchor(spanMapGenerator, name)}` : '';
}
function addComponentExport(params) {
    if (params.generics.has()) {
        addGenericsComponentExport(params);
    }
    else {
        addSimpleComponentExport(params);
    }
}
function getStaticSlotsType(slots, uses$$SlotsInterface) {
    if (uses$$SlotsInterface) {
        return undefined;
    }
    if (!slots || slots.size === 0) {
        return '{}';
    }
    for (const attrs of slots.values()) {
        if (attrs.size > 0) {
            return undefined;
        }
    }
    return ('{' +
        Array.from(slots.keys())
            .map((name) => `'${name}': {}`)
            .join(', ') +
        '}');
}
function addGenericsComponentExport({ ts, events, canHaveAnyProp, exportedNames, componentDocumentation, fileName, mode, usesAccessors, str, isTsFile, generics, usesSlots, slots, uses$$SlotsInterface, isSvelte5, noSvelteComponentTyped, hasTopLevelAwait, emitJsDoc, spanMapGenerator, isolatedDeclarations }) {
    const genericsDef = generics.toDefinitionString();
    const typeAliasGenericsDef = generics.toTypeAliasDefinitionString();
    const genericsRef = generics.toReferencesString();
    const useTSSyntax = isTsFile || !emitJsDoc;
    const templateNames = !useTSSyntax ? generics.getReferences() : [];
    const templateComment = templateNames.length
        ? `/** @template ${templateNames.join(', ')} */\n`
        : '';
    const doc = componentDocumentation.getFormatted();
    const { baseClassName, className } = resolveComponentClassName(ts, str, fileName, mode, spanMapGenerator);
    // Explicit component export annotations are gated on `isolatedDeclarations` because Svelte's
    // `Component<Props, Exports, Bindings>` constrains `Bindings extends keyof Props | ''`.
    // Checking that explicit type reference forces TypeScript to evaluate `keyof Props`, which
    // triggers TS2590 whenever `Props` is a union of large HTML/SVG attribute types (whose
    // `[key: `data-${string}`]` index signature disables TS's primitive-union intersection fast
    // path and overflows the 100,000 cross-product cap). The inferred `__sveltets_2_fn_component`
    // call avoids re-checking `Component`'s constraint. We can remove this `isolatedDeclarations`
    // gate once Svelte fixes `Component`'s `Bindings` constraint and we know it's safe to rely on.
    if (spanMapGenerator &&
        isolatedDeclarations &&
        isSvelte5 &&
        useTSSyntax &&
        (mode !== 'dts' || isTsFile)) {
        const genericRefs = generics.getReferences();
        const staticPropsType = exportedNames.getStaticPropsType(canHaveAnyProp, generics);
        const staticEventsType = events.toTypeString(exportedNames.hoistableInterfaces, exportedNames.isRunesMode(), genericRefs);
        const staticSlotsType = getStaticSlotsType(slots, uses$$SlotsInterface);
        const staticExportsType = exportedNames.getStaticExportsType(generics);
        if (staticPropsType && staticEventsType && staticSlotsType && staticExportsType) {
            const eventsSlotsType = [];
            if (events.hasEvents() || !exportedNames.isRunesMode()) {
                eventsSlotsType.push(`$$events?: ${staticEventsType}`);
            }
            if (usesSlots) {
                eventsSlotsType.push(`$$slots?: ${staticSlotsType}`);
                eventsSlotsType.push(`children?: any`);
            }
            const propsType = !canHaveAnyProp && exportedNames.hasNoProps()
                ? `{${eventsSlotsType.join(', ')}}`
                : `${staticPropsType} & {${eventsSlotsType.join(', ')}}`;
            const bindingsType = exportedNames.createBindingsTypeStr();
            const componentName = className || '$$Component';
            const initializer = mode === 'dts' ? 'null as any' : `__sveltets_2_any(${internalHelpers.renderName})`;
            str.append(`\ninterface $$IsomorphicComponent {\n` +
                `    new ${genericsDef}(options: import('svelte').ComponentConstructorOptions<${staticPropsType + (usesSlots ? '& {children?: any}' : '')}>): import('svelte').SvelteComponent<${staticPropsType}, ${staticEventsType}, ${staticSlotsType}> & { $$bindings?: ${bindingsType} } & ${staticExportsType};\n` +
                `    ${genericsDef}(internal: unknown, props: ${propsType}): ${staticExportsType};\n` +
                `    z_$$bindings?: ${bindingsType};\n` +
                `}\n` +
                `${doc}${defaultExportAnchor(spanMapGenerator, `const ${componentName}`)}: $$IsomorphicComponent = ${initializer};\n` +
                surroundWithIgnoreComments(`type ${componentName}${typeAliasGenericsDef} = InstanceType<typeof ${componentName}${genericsRef}>;\n`) +
                `export default ${componentName};`);
            return;
        }
    }
    function returnType(forPart) {
        return `ReturnType<__sveltets_Render${genericsRef}['${forPart}']>`;
    }
    const renderCall = hasTopLevelAwait
        ? `(await ${internalHelpers.renderName}${useTSSyntax ? genericsRef : ''}())`
        : `${internalHelpers.renderName}${useTSSyntax ? genericsRef : ''}()`;
    // TODO once Svelte 4 compatibility is dropped, we can simplify this, because since TS 4.7 it is possible to use generics
    // like this: `typeof render<T>` - which wasn't possibly before, hence the class + methods workaround.
    let statement = `
${templateComment}class __sveltets_Render${useTSSyntax ? genericsDef : ''} {
    props() {
        return ${props(true, canHaveAnyProp, exportedNames, renderCall)}.props;
    }
    events() {
        return ${_events(events.hasStrictEvents() || exportedNames.isRunesMode(), renderCall)}.events;
    }
    slots() {
        return ${renderCall}.slots;
    }
`;
    // For Svelte 5+ we assume TS > 4.7
    if (isSvelte5 && exportedNames.isRunesMode()) {
        const renderType = hasTopLevelAwait
            ? `Awaited<ReturnType<typeof ${internalHelpers.renderName}${genericsRef}>>`
            : `ReturnType<typeof ${internalHelpers.renderName}${genericsRef}>`;
        if (useTSSyntax) {
            statement = `
class __sveltets_Render${genericsDef} {
    props(): ${renderType}['props'] { return null as any; }
    events(): ${renderType}['events'] { return null as any; }
    slots(): ${renderType}['slots'] { return null as any; }
`;
        }
        else {
            statement = `
${templateComment}class __sveltets_Render {
    /** @returns {${renderType}['props']} */
    props() { return /** @type {any} */ (null); }
    /** @returns {${renderType}['events']} */
    events() { return /** @type {any} */ (null); }
    /** @returns {${renderType}['slots']} */
    slots() { return /** @type {any} */ (null); }
`;
        }
    }
    statement += isSvelte5
        ? `    bindings() { return ${exportedNames.createBindingsStr()}; }
    ${hasTopLevelAwait ? 'async ' : ''}exports() { return ${exportedNames.hasExports() ? `${renderCall}.exports` : '{}'}; }
}\n`
        : '}\n';
    const svelteComponentClass = noSvelteComponentTyped
        ? 'SvelteComponent'
        : 'SvelteComponentTyped';
    const [PropsName] = addTypeExport(str, baseClassName, 'Props');
    const [EventsName] = addTypeExport(str, baseClassName, 'Events');
    const [SlotsName] = addTypeExport(str, baseClassName, 'Slots');
    if (isSvelte5) {
        // Don't add props/events/slots type exports in dts mode for now, maybe someone asks for it to be back,
        // but it's safer to not do it for now to have more flexibility in the future.
        let eventsSlotsType = [];
        if (events.hasEvents() || !exportedNames.isRunesMode()) {
            eventsSlotsType.push(`$$events?: ${returnType('events')}`);
        }
        if (usesSlots) {
            eventsSlotsType.push(`$$slots?: ${returnType('slots')}`);
            eventsSlotsType.push(`children?: any`);
        }
        const propsType = !canHaveAnyProp && exportedNames.hasNoProps()
            ? `{${eventsSlotsType.join(', ')}}`
            : `${returnType('props')} & {${eventsSlotsType.join(', ')}}`;
        const bindingsType = `ReturnType<__sveltets_Render${generics.toReferencesAnyString()}['bindings']>`;
        // Sadly, due to a combination of requirements and TypeScript limitations, we need to always create both a legacy class component and function component type.
        // - Constraints: Need to support Svelte 4 class component types, therefore we need to use __sveltets_2_ensureComponent to transform function components to classes
        // - Limitations: TypeScript is not able to preserve generics during said transformation (i.e. there's no way to express keeping the generic etc)
        // TODO Svelte 6/7: Switch this around and not use new Component in svelte2tsx anymore, which means we can remove the legacy class component. We need something like _ensureFnComponent then.
        if (useTSSyntax) {
            statement +=
                `\ninterface $$IsomorphicComponent {\n` +
                    `    new ${genericsDef}(options: import('svelte').ComponentConstructorOptions<${returnType('props') + (usesSlots ? '& {children?: any}' : '')}>): import('svelte').SvelteComponent<${returnType('props')}, ${returnType('events')}, ${returnType('slots')}> & { $$bindings?: ${returnType('bindings')} } & ${returnType('exports')};\n` +
                    `    ${genericsDef}(internal: unknown, props: ${propsType}): ${returnType('exports')};\n` +
                    `    z_$$bindings?: ${bindingsType};\n` +
                    `}\n` +
                    `${doc}${defaultExportAnchor(spanMapGenerator, `const ${className || '$$Component'}`)}: $$IsomorphicComponent = null as any;\n` +
                    surroundWithIgnoreComments(`type ${className || '$$Component'}${typeAliasGenericsDef} = InstanceType<typeof ${className || '$$Component'}${genericsRef}>;\n`) +
                    `export default ${className || '$$Component'};`;
        }
        else {
            const componentName = className || '$$Component';
            const componentType = `(new ${genericsDef}(options: import('svelte').ComponentConstructorOptions<${returnType('props') + (usesSlots ? '& {children?: any}' : '')}>) => import('svelte').SvelteComponent<${returnType('props')}, ${returnType('events')}, ${returnType('slots')}> & { $$bindings?: ${returnType('bindings')} } & ${returnType('exports')}) & ` +
                `(${genericsDef}(internal: unknown, props: ${propsType}) => ${returnType('exports')}) & ` +
                `{z_$$bindings?: ${bindingsType}}`;
            statement +=
                `\n${templateComment}` +
                    `/** @typedef {${componentType}} $$IsomorphicComponent */\n` +
                    `${doc}/** @type {$$IsomorphicComponent} */ export ${defaultExportAnchor(spanMapGenerator, `const ${componentName}`)} = /** @type {any} */(null);\n` +
                    `/** @typedef {InstanceType<typeof ${componentName}>} ${componentName} */\n` +
                    `export default ${componentName};`;
        }
    }
    else if (mode === 'dts') {
        statement +=
            `export type ${PropsName}${typeAliasGenericsDef} = ${returnType('props')};\n` +
                `export type ${EventsName}${typeAliasGenericsDef} = ${returnType('events')};\n` +
                `export type ${SlotsName}${typeAliasGenericsDef} = ${returnType('slots')};\n` +
                `\n${doc}export default class${classNameOf(spanMapGenerator, className)}${genericsDef} extends ${svelteComponentClass}<${PropsName}${genericsRef}, ${EventsName}${genericsRef}, ${SlotsName}${genericsRef}> {` +
                exportedNames.createClassGetters(genericsRef) +
                (usesAccessors ? exportedNames.createClassAccessors() : '') +
                '\n}';
    }
    else {
        if (useTSSyntax) {
            statement +=
                `\n\nimport { ${svelteComponentClass} as __SvelteComponentTyped__ } from "svelte" \n` +
                    `${doc}export default class${classNameOf(spanMapGenerator, className)}${genericsDef} extends __SvelteComponentTyped__<${returnType('props')}, ${returnType('events')}, ${returnType('slots')}> {` +
                    exportedNames.createClassGetters(genericsRef) +
                    (usesAccessors ? exportedNames.createClassAccessors() : '') +
                    '\n}';
        }
        else {
            statement +=
                `\n\nimport { ${svelteComponentClass} as __SvelteComponentTyped__ } from "svelte" \n` +
                    `/**` +
                    templateNames.map((t) => ` * @template ${t}\n`).join('') +
                    ` * @extends {__SvelteComponentTyped__<${returnType('props')}, ${returnType('events')}, ${returnType('slots')}>}\n` +
                    ` */\n` +
                    `export default class${classNameOf(spanMapGenerator, className)} extends __SvelteComponentTyped__ {` +
                    exportedNames.createClassGetters(genericsRef) +
                    (usesAccessors ? exportedNames.createClassAccessors() : '') +
                    '\n}';
        }
    }
    str.append(statement);
}
function addSimpleComponentExport({ ts, events, isTsFile, canHaveAnyProp, exportedNames, componentDocumentation, fileName, mode, usesAccessors, str, usesSlots, slots, uses$$SlotsInterface, generics, noSvelteComponentTyped, isSvelte5, hasTopLevelAwait, emitJsDoc, spanMapGenerator, isolatedDeclarations }) {
    const renderCall = hasTopLevelAwait
        ? `$${internalHelpers.renderName}`
        : `${internalHelpers.renderName}()`;
    const awaitDeclaration = hasTopLevelAwait
        ? // tsconfig could disallow top-level await, so we need to wrap it in ignore
            surroundWithIgnoreComments(`const $${internalHelpers.renderName} = await ${internalHelpers.renderName}();`) + '\n'
        : '';
    const propDef = props(isTsFile, canHaveAnyProp, exportedNames, _events(events.hasStrictEvents(), renderCall));
    const doc = componentDocumentation.getFormatted();
    const { baseClassName, className } = resolveComponentClassName(ts, str, fileName, mode, spanMapGenerator);
    const componentName = className || '$$Component';
    const isFnComponent = isSvelte5 && exportedNames.isRunesMode() && !usesSlots && !events.hasEvents();
    // Explicit component export annotations are gated on `isolatedDeclarations` because Svelte's
    // `Component<Props, Exports, Bindings>` constrains `Bindings extends keyof Props | ''`.
    // Checking that explicit type reference forces TypeScript to evaluate `keyof Props`, which
    // triggers TS2590 whenever `Props` is a union of large HTML/SVG attribute types (whose
    // `[key: `data-${string}`]` index signature disables TS's primitive-union intersection fast
    // path and overflows the 100,000 cross-product cap). The inferred `__sveltets_2_fn_component`
    // call avoids re-checking `Component`'s constraint. We can remove this `isolatedDeclarations`
    // gate once Svelte fixes `Component`'s `Bindings` constraint and we know it's safe to rely on.
    const canAnnotate = !!spanMapGenerator && !!isolatedDeclarations && isSvelte5 && (mode !== 'dts' || isTsFile);
    let staticComponentType;
    let staticJsDocComponentType;
    if (canAnnotate) {
        const staticPropsType = exportedNames.getStaticPropsType(canHaveAnyProp, generics);
        const staticExportsType = exportedNames.getStaticExportsType(generics);
        const staticBindingsType = exportedNames.createBindingsTypeStr();
        if (isFnComponent) {
            if (staticPropsType && staticExportsType) {
                const bindingsArg = exportedNames.hasBindings()
                    ? surroundWithIgnoreComments(staticBindingsType)
                    : staticBindingsType;
                staticComponentType = `import("svelte").Component<${staticPropsType}, ${staticExportsType}, ${bindingsArg}>`;
                staticJsDocComponentType = `import("svelte").Component<${staticPropsType}, ${staticExportsType}, ${staticBindingsType}>`;
            }
        }
        else {
            const staticEventsType = events.toTypeString(exportedNames.hoistableInterfaces, false, []);
            const staticSlotsType = getStaticSlotsType(slots, uses$$SlotsInterface);
            if (staticPropsType && staticEventsType && staticSlotsType && staticExportsType) {
                const prefix = mode === 'dts' ? '$$__sveltets_2_' : '__sveltets_2_';
                const effectivePropsType = usesSlots
                    ? `${prefix}PropsWithChildren<${staticPropsType}, ${staticSlotsType}>`
                    : staticPropsType;
                staticComponentType = `${prefix}IsomorphicComponent<${effectivePropsType}, ${staticEventsType}, ${staticSlotsType}, ${staticExportsType}, ${staticBindingsType}>`;
                staticJsDocComponentType = staticComponentType;
            }
        }
    }
    let statement;
    if (mode === 'dts') {
        const typeAnnotation = staticComponentType ? `: ${staticComponentType}` : '';
        if (isFnComponent) {
            statement =
                `\n${awaitDeclaration}${doc}${defaultExportAnchor(spanMapGenerator, `const ${componentName}`)}${typeAnnotation} = __sveltets_2_fn_component(${renderCall});\n` +
                    `type ${componentName} = ReturnType<typeof ${componentName}>;\n` +
                    `export default ${componentName};`;
        }
        else if (isSvelte5) {
            // Inline definitions from Svelte shims; else dts files will reference the globals which will be unresolved
            statement =
                `\ninterface $$__sveltets_2_IsomorphicComponent<Props extends Record<string, any> = any, Events extends Record<string, any> = any, Slots extends Record<string, any> = any, Exports = {}, Bindings = string> {
    new (options: import('svelte').ComponentConstructorOptions<Props>): import('svelte').SvelteComponent<Props, Events, Slots> & { $$bindings?: Bindings } & Exports;
    (internal: unknown, props: ${!canHaveAnyProp && exportedNames.hasNoProps() ? '{$$events?: Events, $$slots?: Slots}' : 'Props & {$$events?: Events, $$slots?: Slots}'}): Exports & { $set?: any, $on?: any };
    z_$$bindings?: Bindings;
}\n` +
                    (usesSlots
                        ? `type $$__sveltets_2_PropsWithChildren<Props, Slots> = Props &
    (Slots extends { default: any }
        ? Props extends Record<string, never>
        ? any
        : { children?: any }
        : {});
        declare function $$__sveltets_2_isomorphic_component_slots<
            Props extends Record<string, any>, Events extends Record<string, any>, Slots extends Record<string, any>, Exports extends Record<string, any>, Bindings extends string
        >(klass: {props: Props, events: Events, slots: Slots, exports?: Exports, bindings?: Bindings }): $$__sveltets_2_IsomorphicComponent<$$__sveltets_2_PropsWithChildren<Props, Slots>, Events, Slots, Exports, Bindings>;\n`
                        : `
declare function $$__sveltets_2_isomorphic_component<
    Props extends Record<string, any>, Events extends Record<string, any>, Slots extends Record<string, any>, Exports extends Record<string, any>, Bindings extends string
>(klass: {props: Props, events: Events, slots: Slots, exports?: Exports, bindings?: Bindings }): $$__sveltets_2_IsomorphicComponent<Props, Events, Slots, Exports, Bindings>;\n`) +
                    `${awaitDeclaration}${doc}${defaultExportAnchor(spanMapGenerator, `const ${componentName}`)}${typeAnnotation} = $$__sveltets_2_isomorphic_component${usesSlots ? '_slots' : ''}(${propDef});\n` +
                    // TODO for JS files the d.ts output of this type is broken: TypeScript's declaration emit for JS files
                    // re-serializes TS-syntax type aliases and drops the module qualifier of `import('svelte').SvelteComponent`
                    // in the process, so the d.ts references `SvelteComponent` without importing it. This happens even when
                    // writing `import('svelte').SvelteComponent<..>` explicitly here, and adding an import (named or namespace)
                    // doesn't help either because TypeScript removes it. A JSDoc `@typedef` would produce correct output, but
                    // typedefs are always exported, so the const would need to be exported, too (else they don't merge) -
                    // which means the d.ts would contain a named export that doesn't exist at runtime.
                    surroundWithIgnoreComments(`type ${componentName} = InstanceType<typeof ${componentName}>;\n`) +
                    `export default ${componentName};`;
        }
        else if (isTsFile) {
            const svelteComponentClass = noSvelteComponentTyped
                ? 'SvelteComponent'
                : 'SvelteComponentTyped';
            const [PropsName, PropsExport] = addTypeExport(str, baseClassName, 'Props');
            const [EventsName, EventsExport] = addTypeExport(str, baseClassName, 'Events');
            const [SlotsName, SlotsExport] = addTypeExport(str, baseClassName, 'Slots');
            statement =
                `\nconst __propDef = ${propDef};\n` +
                    PropsExport +
                    EventsExport +
                    SlotsExport +
                    `\n${doc}export default class${classNameOf(spanMapGenerator, className)} extends ${svelteComponentClass}<${PropsName}, ${EventsName}, ${SlotsName}> {` +
                    exportedNames.createClassGetters() +
                    (usesAccessors ? exportedNames.createClassAccessors() : '') +
                    '\n}';
        }
        else {
            statement =
                `\nconst __propDef = ${propDef};\n` +
                    `/** @typedef {typeof __propDef.props}  ${baseClassName}Props */\n` +
                    `/** @typedef {typeof __propDef.events}  ${baseClassName}Events */\n` +
                    `/** @typedef {typeof __propDef.slots}  ${baseClassName}Slots */\n` +
                    `\n${doc}export default class${classNameOf(spanMapGenerator, className)} extends __sveltets_2_createSvelte2TsxComponent(${propDef}) {` +
                    exportedNames.createClassGetters() +
                    (usesAccessors ? exportedNames.createClassAccessors() : '') +
                    '\n}';
        }
    }
    else {
        if (isSvelte5) {
            // When emitting JSDoc (JS files in incremental mode), we use @typedef instead of
            // TS type syntax, and must export the const so declaration-merging with @typedef works.
            const useTypeScriptSyntax = isTsFile || !emitJsDoc;
            const jsDocType = !useTypeScriptSyntax && staticJsDocComponentType
                ? `/** @type {${staticJsDocComponentType}} */\n`
                : '';
            const tsType = useTypeScriptSyntax && staticComponentType ? `: ${staticComponentType}` : '';
            if (isFnComponent) {
                statement =
                    `\n${awaitDeclaration}${doc}${jsDocType}${useTypeScriptSyntax ? '' : 'export '}${defaultExportAnchor(spanMapGenerator, `const ${componentName}`)}${tsType} = __sveltets_2_fn_component(${renderCall});\n` +
                        // Surround the type with ignore comments so it is filtered out from go-to-definition etc,
                        // which for some editors can cause duplicates
                        surroundWithIgnoreComments(useTypeScriptSyntax
                            ? `type ${componentName} = ReturnType<typeof ${componentName}>;\n`
                            : `/** @typedef {ReturnType<typeof ${componentName}>} ${componentName} */\n`) +
                        `export default ${componentName};`;
            }
            else {
                statement =
                    `\n${awaitDeclaration}${doc}${jsDocType}${useTypeScriptSyntax ? '' : 'export '}${defaultExportAnchor(spanMapGenerator, `const ${componentName}`)}${tsType} = __sveltets_2_isomorphic_component${usesSlots ? '_slots' : ''}(${propDef});\n` +
                        surroundWithIgnoreComments(useTypeScriptSyntax
                            ? `type ${componentName} = InstanceType<typeof ${componentName}>;\n`
                            : `/** @typedef {InstanceType<typeof ${componentName}>} ${componentName} */\n`) +
                        `export default ${componentName};`;
            }
        }
        else {
            statement =
                `\n\n${doc}export default class${classNameOf(spanMapGenerator, className)} extends __sveltets_2_createSvelte2TsxComponent(${propDef}) {` +
                    exportedNames.createClassGetters() +
                    (usesAccessors ? exportedNames.createClassAccessors() : '') +
                    '\n}';
        }
    }
    str.append(statement);
}
function addTypeExport(str, className, type) {
    const exportName = className + type;
    if (!new RegExp(`\\W${exportName}\\W`).test(str.original)) {
        return [
            exportName,
            `export type ${exportName} = typeof __propDef.${type.toLowerCase()};\n`
        ];
    }
    let replacement = exportName + '_';
    while (str.original.includes(replacement)) {
        replacement += '_';
    }
    if (
    // Check if there's already an export with the same name
    !new RegExp(`export ((const|let|var|class|interface|type) ${exportName}\\W|{[^}]*?${exportName}(}|\\W.*?}))`).test(str.original)) {
        return [
            replacement,
            `type ${replacement} = typeof __propDef.${type.toLowerCase()};\nexport { ${replacement} as ${exportName} };\n`
        ];
    }
    else {
        return [
            replacement,
            // we assume that the author explicitly named the type the same and don't export the generated type (which has an unstable name)
            `type ${replacement} = typeof __propDef.${type.toLowerCase()};\n`
        ];
    }
}
function _events(strictEvents, renderStr) {
    return strictEvents ? renderStr : `__sveltets_2_with_any_event(${renderStr})`;
}
function props(isTsFile, canHaveAnyProp, exportedNames, renderStr) {
    if (exportedNames.isRunesMode()) {
        return renderStr;
    }
    else if (isTsFile) {
        return canHaveAnyProp ? `__sveltets_2_with_any(${renderStr})` : renderStr;
    }
    else {
        const optionalProps = exportedNames.createOptionalPropsArray();
        const partial = `__sveltets_2_partial${canHaveAnyProp ? '_with_any' : ''}`;
        return optionalProps.length > 0
            ? `${partial}([${optionalProps.join(',')}], ${renderStr})`
            : `${partial}(${renderStr})`;
    }
}
function resolveComponentClassName(ts, str, fileName, mode, spanMapGenerator) {
    const baseClassName = fileName ? classNameFromFilename(fileName, false) : undefined;
    if (!baseClassName) {
        return { baseClassName: undefined, className: undefined };
    }
    const needsSuffix = spanMapGenerator
        ? RESERVED_COMPONENT_NAMES.has(baseClassName) ||
            containsIdentifier(ts, str.toString(), baseClassName)
        : mode !== 'dts';
    return {
        baseClassName,
        className: needsSuffix ? `${baseClassName}${COMPONENT_SUFFIX}` : baseClassName
    };
}
/**
 * Checks whether `name` appears as an identifier (or inside a JSDoc comment) in `code`,
 * ignoring string literals, regex literals, non-JSDoc comments, aliased named imports
 * (`import { Name as Alias }`), and property accesses (`.Name`, `?.Name`).
 */
function containsIdentifier(ts, code, name) {
    var _a;
    if (!code.includes(name)) {
        return false;
    }
    const nameRegex = new RegExp(`\\b${name}\\b`);
    if (!nameRegex.test(code)) {
        return false;
    }
    const sk = ts.SyntaxKind;
    const scanner = ts.createScanner(ts.ScriptTarget.Latest, /* skipTrivia */ false, 0, code);
    const eofToken = (_a = sk.EndOfFileToken) !== null && _a !== void 0 ? _a : sk.EndOfFile;
    const templateBraceDepths = [];
    let prevToken = sk.Unknown;
    let importState = 'none';
    let pendingNamedImportMatch = false;
    while (true) {
        let token = scanner.scan();
        if (token === eofToken) {
            return pendingNamedImportMatch;
        }
        if ((token === sk.SlashToken || token === sk.SlashEqualsToken) &&
            !isExpressionEndToken(ts, prevToken)) {
            token = scanner.reScanSlashToken();
        }
        const isTrivia = token === sk.WhitespaceTrivia ||
            token === sk.NewLineTrivia ||
            token === sk.SingleLineCommentTrivia ||
            token === sk.MultiLineCommentTrivia;
        if (token === sk.MultiLineCommentTrivia) {
            const text = scanner.getTokenText();
            if (text.startsWith('/**') && nameRegex.test(text)) {
                return true;
            }
        }
        if (isTrivia) {
            continue;
        }
        if (pendingNamedImportMatch) {
            if (token === sk.AsKeyword) {
                pendingNamedImportMatch = false;
            }
            else {
                return true;
            }
        }
        if (token === sk.Identifier) {
            if (scanner.getTokenText() === name &&
                prevToken !== sk.DotToken &&
                prevToken !== sk.QuestionDotToken) {
                if (importState === 'named' && prevToken !== sk.AsKeyword) {
                    // Defer until we see whether the next token is `as` (`import { Name as Alias }`)
                    pendingNamedImportMatch = true;
                }
                else {
                    return true;
                }
            }
        }
        else if (token === sk.TemplateHead) {
            templateBraceDepths.push(0);
        }
        else if (token === sk.OpenBraceToken && templateBraceDepths.length > 0) {
            templateBraceDepths[templateBraceDepths.length - 1]++;
        }
        else if (token === sk.CloseBraceToken && templateBraceDepths.length > 0) {
            if (templateBraceDepths[templateBraceDepths.length - 1] === 0) {
                token = scanner.reScanTemplateToken(false);
                if (token === sk.TemplateTail) {
                    templateBraceDepths.pop();
                }
            }
            else {
                templateBraceDepths[templateBraceDepths.length - 1]--;
            }
        }
        else if (token === sk.NoSubstitutionTemplateLiteral && scanner.isUnterminated()) {
            // Unterminated backtick (e.g. incomplete code) — bail out conservatively
            return true;
        }
        if (templateBraceDepths.length === 0) {
            if (token === sk.ImportKeyword &&
                prevToken !== sk.DotToken &&
                prevToken !== sk.QuestionDotToken) {
                importState = 'clause';
            }
            else if (importState === 'clause') {
                if (token === sk.OpenBraceToken) {
                    importState = 'named';
                }
                else if (token !== sk.TypeKeyword &&
                    token !== sk.Identifier &&
                    token !== sk.CommaToken) {
                    importState = 'none';
                }
            }
            else if (importState === 'named' && token === sk.CloseBraceToken) {
                importState = 'none';
            }
        }
        prevToken = token;
    }
}
function isExpressionEndToken(ts, token) {
    const sk = ts.SyntaxKind;
    return (token === sk.Identifier ||
        token === sk.NumericLiteral ||
        token === sk.BigIntLiteral ||
        token === sk.StringLiteral ||
        token === sk.NoSubstitutionTemplateLiteral ||
        token === sk.TemplateTail ||
        token === sk.RegularExpressionLiteral ||
        token === sk.CloseParenToken ||
        token === sk.CloseBracketToken ||
        token === sk.PlusPlusToken ||
        token === sk.MinusMinusToken ||
        token === sk.ThisKeyword ||
        token === sk.SuperKeyword ||
        token === sk.TrueKeyword ||
        token === sk.FalseKeyword ||
        token === sk.NullKeyword);
}
/**
 * Returns a Svelte-compatible component name from a filename. Svelte
 * components must use capitalized tags, so we try to transform the filename.
 *
 * https://svelte.dev/docs#Tags
 */
function classNameFromFilename(filename, appendSuffix) {
    var _a;
    try {
        const withoutExtensions = (_a = path__default.parse(filename).name) === null || _a === void 0 ? void 0 : _a.split('.')[0];
        // Although "-" is invalid, we leave it in, pascal-case-handling will throw it out later
        const withoutInvalidCharacters = withoutExtensions.replace(/[^A-Za-z_\d-]/g, '');
        // Although _ and $ are valid first characters for classes, they are invalid first characters
        // for tag names. For a better import autocompletion experience, we therefore throw them out.
        const firstValidCharIdx = withoutInvalidCharacters.search(/[A-Za-z]/);
        const withoutLeadingInvalidCharacters = withoutInvalidCharacters.slice(firstValidCharIdx);
        const inPascalCase = pascalCase(withoutLeadingInvalidCharacters);
        const finalName = firstValidCharIdx === -1 ? `A${inPascalCase}` : inPascalCase;
        return `${finalName}${appendSuffix ? COMPONENT_SUFFIX : ''}`;
    }
    catch (error) {
        console.warn(`Failed to create a name for the component class from filename ${filename}`);
        return undefined;
    }
}

function createRenderFunction({ str, scriptTag, scriptDestination, slots, events, exportedNames, uses$$props, uses$$restProps, uses$$slots, uses$$SlotsInterface, generics, hasTopLevelAwait, isTsFile, mode, emitJsDoc = false }) {
    const htmlx = str.original;
    let propsDecl = '';
    const useTypescriptSyntax = isTsFile || !emitJsDoc;
    const templateNames = useTypescriptSyntax ? [] : generics.getReferences();
    const templateComment = !useTypescriptSyntax && templateNames.length
        ? `\n/** @template ${templateNames.join(', ')} */\n`
        : '';
    if (uses$$props) {
        propsDecl += ' let $$props = __sveltets_2_allPropsType();';
    }
    if (uses$$restProps) {
        propsDecl += ' let $$restProps = __sveltets_2_restPropsType();';
    }
    if (uses$$slots) {
        propsDecl +=
            ' let $$slots = __sveltets_2_slotsType({' +
                Array.from(slots.keys())
                    .map((name) => `'${name}': ''`)
                    .join(', ') +
                '});';
    }
    const slotTypeReference = uses$$SlotsInterface ? '<$$Slots>' : '';
    const slotDeclaration = useTypescriptSyntax || !slotTypeReference
        ? `;const __sveltets_createSlot = __sveltets_2_createCreateSlot${slotTypeReference}();`
        : `/** @type {ReturnType<typeof __sveltets_2_createCreateSlot${slotTypeReference}>} */ const __sveltets_createSlot = __sveltets_2_createCreateSlot();`;
    const slotsDeclaration = slots.size > 0 && mode !== 'dts' ? '\n' + surroundWithIgnoreComments(slotDeclaration) : '';
    if (scriptTag) {
        //I couldn't get magicstring to let me put the script before the <> we prepend during conversion of the template to jsx, so we just close it instead
        const scriptTagEnd = htmlx.lastIndexOf('>', scriptTag.content.start) + 1;
        str.overwrite(scriptTag.start, scriptTag.start + 1, ';', { contentOnly: true });
        if (generics.genericsAttr) {
            let start = generics.genericsAttr.value[0].start;
            let end = generics.genericsAttr.value[0].end;
            if (htmlx.charAt(start) === '"' || htmlx.charAt(start) === "'") {
                start++;
                end--;
            }
            str.overwrite(scriptTag.start + 1, start - 1, `${templateComment}${hasTopLevelAwait ? 'async ' : ''}function ${internalHelpers.renderName}`);
            if (useTypescriptSyntax) {
                str.overwrite(start - 1, start, isTsFile ? '<' : `<${IGNORE_START_COMMENT}`); // if the generics are unused, only this char is colored opaque
                str.overwrite(end, scriptTagEnd, `>${isTsFile ? '' : IGNORE_END_COMMENT}() {${propsDecl}\n`);
            }
            else {
                str.overwrite(start - 1, start, '');
                str.overwrite(start, end, '');
                str.overwrite(end, scriptTagEnd, `() {${propsDecl}\n`);
            }
        }
        else {
            str.overwrite(scriptTag.start + 1, scriptTagEnd, `${templateComment}${hasTopLevelAwait ? 'async ' : ''}function ${internalHelpers.renderName}${useTypescriptSyntax ? generics.toDefinitionString(true) : ''}() {${propsDecl}\n`);
        }
        const scriptEndTagStart = htmlx.lastIndexOf('<', scriptTag.end - 1);
        // wrap template with callback
        str.overwrite(scriptEndTagStart, scriptTag.end, `${slotsDeclaration};\nasync () => {`, {
            contentOnly: true
        });
    }
    else {
        str.prependRight(scriptDestination, `;${templateComment}${hasTopLevelAwait ? 'async ' : ''}function ${internalHelpers.renderName}${useTypescriptSyntax ? generics.toDefinitionString(true) : ''}() {` +
            `${propsDecl}${slotsDeclaration}\nasync () => {`);
    }
    const slotsAsDef = uses$$SlotsInterface
        ? '{} as unknown as $$Slots'
        : '{' +
            Array.from(slots.entries())
                .map(([name, attrs]) => {
                return `'${name}': {${slotAttributesToString(attrs)}}`;
            })
                .join(', ') +
            '}';
    const returnString = `\nreturn { props: ${exportedNames.createPropsStr(uses$$props || uses$$restProps)}` +
        exportedNames.createExportsStr() +
        `, slots: ${slotsAsDef}` +
        `, events: ${events.toDefString()} }}`;
    // wrap template with callback
    str.append('};');
    str.append(returnString);
}
function slotAttributesToString(attrs) {
    return Array.from(attrs.entries())
        .map(([exportName, expr]) => {
        if (exportName.startsWith('__spread__'))
            return `...${expr}`;
        // Slot attributes such as data-id aren't necessarily JS identifiers.
        const key = /^[a-zA-Z_$][\w$]*$/.test(exportName)
            ? exportName
            : JSON.stringify(exportName);
        return `${key}:${expr}`;
    })
        .join(', ');
}

/**
 * Prepends a string at the given index in a way that the source map maps the appended string
 * to the given character, not the previous character (as MagicString's other methods would).
 */
function preprendStr(str, index, toAppend, removeExisting) {
    const prepends = updatePrepends(str, index, toAppend, removeExisting);
    toAppend = prepends.join('');
    str.overwrite(index, index + 1, toAppend + str.original.charAt(index), { contentOnly: true });
    return str;
}
/**
 * Overwrites a string at the given range but also keeps the other preprends from `prependStr`
 * if not explicitly told otherwise.
 */
function overwriteStr(str, start, end, toOverwrite, removeExisting) {
    const prepends = updatePrepends(str, start, toOverwrite, removeExisting);
    toOverwrite = prepends.join('');
    str.overwrite(start, end, toOverwrite, { contentOnly: true });
    return str;
}
function updatePrepends(str, index, toAppend, removeExisting) {
    str.__prepends__ = str.__prepends__ || new Map();
    const prepends = removeExisting ? [] : str.__prepends__.get(index) || [];
    prepends.push(toAppend);
    str.__prepends__.set(index, prepends);
    return prepends;
}
/**
 * Returns the prepends that were added at the given index (if any).
 */
function getCurrentPrepends(str, index) {
    var _a;
    return ((_a = str.__prepends__) === null || _a === void 0 ? void 0 : _a.get(index)) || [];
}

/**
 * Collects all imports and module-level declarations to then find out which interfaces/types are hoistable.
 */
class HoistableInterfaces {
    constructor(ts, hoistAllPublicTypes = false) {
        this.ts = ts;
        this.hoistAllPublicTypes = hoistAllPublicTypes;
        this.module_types = new Set();
        this.disallowed_types = new Set();
        this.disallowed_values = new Set();
        this.interface_map = new Map();
        this.props_interface = {
            name: '',
            node: null,
            type_deps: new Set(),
            value_deps: new Set()
        };
        this.public_type_roots = new Set();
        this.hoisted_names = new Set();
    }
    analyzeSnippets(rootSnippets) {
        let prev_disallowed_values_size;
        // we need to recalculate the disallowed values until they are stable because
        // one snippet might depend on another snippet which was previously hoistable
        while (prev_disallowed_values_size == null ||
            this.disallowed_values.size !== prev_disallowed_values_size) {
            prev_disallowed_values_size = this.disallowed_values.size;
            for (const [, , globals, name] of rootSnippets) {
                const hoist_to_module = globals.size === 0 ||
                    [...globals.keys()].every((id) => this.isAllowedReference(id));
                if (!hoist_to_module) {
                    this.disallowed_values.add(name);
                }
            }
        }
    }
    /** should be called before analyzeInstanceScriptNode */
    analyzeModuleScriptNode(node) {
        // Handle Import Declarations
        if (this.ts.isImportDeclaration(node) && node.importClause) {
            const is_type_only = node.importClause.isTypeOnly;
            if (node.importClause.namedBindings &&
                this.ts.isNamedImports(node.importClause.namedBindings)) {
                node.importClause.namedBindings.elements.forEach((element) => {
                    const import_name = element.name.text;
                    if (is_type_only || element.isTypeOnly) {
                        this.module_types.add(import_name);
                    }
                });
            }
            // Handle default imports
            if (node.importClause.name) {
                const default_import = node.importClause.name.text;
                if (is_type_only) {
                    this.module_types.add(default_import);
                }
            }
            // Handle namespace imports
            if (node.importClause.namedBindings &&
                this.ts.isNamespaceImport(node.importClause.namedBindings)) {
                const namespace_import = node.importClause.namedBindings.name.text;
                if (is_type_only) {
                    this.module_types.add(namespace_import);
                }
            }
        }
        if (this.ts.isTypeAliasDeclaration(node)) {
            this.module_types.add(node.name.text);
        }
        if (this.ts.isInterfaceDeclaration(node)) {
            this.module_types.add(node.name.text);
        }
        if (this.ts.isEnumDeclaration(node)) {
            this.module_types.add(node.name.text);
        }
        if (this.ts.isModuleDeclaration(node) && this.ts.isIdentifier(node.name)) {
            this.module_types.add(node.name.text);
        }
    }
    analyzeInstanceScriptNode(node) {
        var _a, _b, _c, _d, _e, _f, _g;
        // Handle Import Declarations
        if (this.ts.isImportDeclaration(node) && node.importClause) {
            const is_type_only = node.importClause.isTypeOnly;
            if (node.importClause.namedBindings &&
                this.ts.isNamedImports(node.importClause.namedBindings)) {
                node.importClause.namedBindings.elements.forEach((element) => {
                    const import_name = element.name.text;
                    if (is_type_only) {
                        this.module_types.add(import_name);
                    }
                });
            }
            // Handle default imports
            if (node.importClause.name) {
                const default_import = node.importClause.name.text;
                if (is_type_only) {
                    this.module_types.add(default_import);
                }
            }
            // Handle namespace imports
            if (node.importClause.namedBindings &&
                this.ts.isNamespaceImport(node.importClause.namedBindings)) {
                const namespace_import = node.importClause.namedBindings.name.text;
                if (is_type_only) {
                    this.module_types.add(namespace_import);
                }
            }
        }
        // Handle Interface Declarations
        if (this.ts.isInterfaceDeclaration(node)) {
            const interface_name = node.name.text;
            const type_dependencies = new Set();
            const value_dependencies = new Set();
            const generics = (_b = (_a = node.typeParameters) === null || _a === void 0 ? void 0 : _a.map((param) => param.name.text)) !== null && _b !== void 0 ? _b : [];
            if (this.hoistAllPublicTypes && ((_c = node.typeParameters) === null || _c === void 0 ? void 0 : _c.length)) {
                this.collectTypeParameterDependencies(node.typeParameters, type_dependencies, value_dependencies, generics, interface_name);
            }
            node.members.forEach((member) => {
                if (this.hoistAllPublicTypes &&
                    (member.kind === this.ts.SyntaxKind.MethodSignature ||
                        member.kind === this.ts.SyntaxKind.CallSignature ||
                        member.kind === this.ts.SyntaxKind.ConstructSignature)) {
                    this.collectTypeDependencies(member, type_dependencies, value_dependencies, generics, interface_name);
                    return;
                }
                if (this.hoistAllPublicTypes &&
                    member.name &&
                    this.ts.isComputedPropertyName(member.name)) {
                    this.collectTypeDependencies(member.name, type_dependencies, value_dependencies, generics, interface_name);
                }
                if (this.ts.isPropertySignature(member) && member.type) {
                    this.collectTypeDependencies(member.type, type_dependencies, value_dependencies, generics, interface_name);
                }
                else if (this.ts.isIndexSignatureDeclaration(member)) {
                    this.collectTypeDependencies(member.type, type_dependencies, value_dependencies, generics, interface_name);
                    member.parameters.forEach((param) => {
                        this.collectTypeDependencies(param.type, type_dependencies, value_dependencies, generics, interface_name);
                    });
                }
            });
            (_d = node.heritageClauses) === null || _d === void 0 ? void 0 : _d.forEach((clause) => {
                // TypeScript 6 parses these as ExpressionWithTypeArguments,
                // TypeScript 7 parses the ones of interfaces as TypeReferences
                clause.types.forEach((type) => {
                    var _a;
                    const expression = this.ts.isTypeReferenceNode(type)
                        ? type.typeName
                        : type.expression;
                    if (this.ts.isIdentifier(expression)) {
                        const type_name = expression.text;
                        if (!generics.includes(type_name)) {
                            type_dependencies.add(type_name);
                        }
                    }
                    (_a = type.typeArguments) === null || _a === void 0 ? void 0 : _a.forEach((typeArgument) => this.collectTypeDependencies(typeArgument, type_dependencies, value_dependencies, generics, interface_name));
                });
            });
            if (this.module_types.has(interface_name) ||
                (this.hoistAllPublicTypes &&
                    (this.disallowed_types.has(interface_name) ||
                        this.interface_map.has(interface_name)))) {
                // shadowed or merged declarations; don't split across scopes
                this.disallowed_types.add(interface_name);
                this.interface_map.delete(interface_name);
            }
            else {
                this.interface_map.set(interface_name, {
                    type_deps: type_dependencies,
                    value_deps: value_dependencies,
                    node
                });
            }
        }
        // Handle Type Alias Declarations
        if (this.ts.isTypeAliasDeclaration(node)) {
            const alias_name = node.name.text;
            const type_dependencies = new Set();
            const value_dependencies = new Set();
            const generics = (_f = (_e = node.typeParameters) === null || _e === void 0 ? void 0 : _e.map((param) => param.name.text)) !== null && _f !== void 0 ? _f : [];
            if (this.hoistAllPublicTypes && ((_g = node.typeParameters) === null || _g === void 0 ? void 0 : _g.length)) {
                this.collectTypeParameterDependencies(node.typeParameters, type_dependencies, value_dependencies, generics, alias_name);
            }
            this.collectTypeDependencies(node.type, type_dependencies, value_dependencies, generics, alias_name);
            if (this.module_types.has(alias_name) ||
                (this.hoistAllPublicTypes &&
                    (this.disallowed_types.has(alias_name) || this.interface_map.has(alias_name)))) {
                // shadowed or duplicate declarations; we can't hoist
                this.disallowed_types.add(alias_name);
                this.interface_map.delete(alias_name);
            }
            else {
                this.interface_map.set(alias_name, {
                    type_deps: type_dependencies,
                    value_deps: value_dependencies,
                    node
                });
            }
        }
        // Handle top-level declarations: They could shadow module declarations; delete them from the set of allowed import values
        if (this.ts.isVariableStatement(node)) {
            node.declarationList.declarations.forEach((declaration) => {
                if (this.ts.isIdentifier(declaration.name)) {
                    this.disallowed_values.add(declaration.name.text);
                }
                else {
                    const walk = (node) => {
                        if (this.ts.isIdentifier(node) &&
                            this.ts.isBindingElement(node.parent) &&
                            node.parent.name === node) {
                            this.disallowed_values.add(node.text);
                        }
                        this.ts.forEachChild(node, walk);
                    };
                    walk(declaration.name);
                }
            });
        }
        if (this.ts.isFunctionDeclaration(node) && node.name) {
            this.disallowed_values.add(node.name.text);
        }
        if (this.ts.isClassDeclaration(node) && node.name) {
            if (this.hoistAllPublicTypes) {
                this.disallowed_types.add(node.name.text);
            }
            this.disallowed_values.add(node.name.text);
        }
        if (this.ts.isEnumDeclaration(node)) {
            if (this.hoistAllPublicTypes) {
                this.disallowed_types.add(node.name.text);
            }
            this.disallowed_values.add(node.name.text);
        }
        // namespace declaration should not be in the instance script.
        // Only adding the top-level name to the disallowed list,
        // so that at least there won't a confusing error message of "can't find namespace Foo"
        if (this.ts.isModuleDeclaration(node) && this.ts.isIdentifier(node.name)) {
            this.disallowed_types.add(node.name.text);
            this.disallowed_values.add(node.name.text);
        }
    }
    analyze$propsRune(node) {
        if (node.type) {
            const props_type = node.type;
            if (this.ts.isTypeReferenceNode(props_type)) {
                const name = this.getEntityNameRoot(props_type.typeName);
                const interface_node = this.interface_map.get(name);
                if (interface_node) {
                    this.props_interface.name = name;
                    this.props_interface.type_deps = interface_node.type_deps;
                    this.props_interface.value_deps = interface_node.value_deps;
                }
                if (this.hoistAllPublicTypes) {
                    this.addPublicTypeNodes([props_type]);
                }
            }
            else {
                this.props_interface.name = '$$ComponentProps';
                this.props_interface.node = props_type;
                this.collectTypeDependencies(props_type, this.props_interface.type_deps, this.props_interface.value_deps, [], undefined);
            }
        }
    }
    addPublicTypeNodes(nodes, allowedTypeParams = []) {
        const typeDeps = new Set();
        const valueDeps = new Set();
        for (const node of nodes) {
            this.collectTypeDependencies(node, typeDeps, valueDeps, allowedTypeParams, undefined);
        }
        for (const dep of typeDeps) {
            this.public_type_roots.add(dep);
        }
    }
    markHoisted(name) {
        this.hoisted_names.add(name);
    }
    isHoisted(name) {
        return this.hoisted_names.has(name);
    }
    canReferenceTypeNodeAtModuleLevel(node, allowedTypeParams = []) {
        const typeDeps = new Set();
        const valueDeps = new Set();
        this.collectTypeDependencies(node, typeDeps, valueDeps, allowedTypeParams, undefined);
        for (const dep of typeDeps) {
            if (this.disallowed_types.has(dep)) {
                return false;
            }
            if (this.interface_map.has(dep) && !this.hoisted_names.has(dep)) {
                return false;
            }
        }
        for (const dep of valueDeps) {
            if (!this.isAllowedReference(dep)) {
                return false;
            }
        }
        return true;
    }
    addDisallowed(names) {
        for (const name of names) {
            this.disallowed_values.add(name);
        }
    }
    /**
     * Traverses the AST to collect import statements and top-level interfaces,
     * then determines which interfaces can be hoisted.
     */
    determineHoistableInterfaces(generics = []) {
        const hoistable_interfaces = new Map();
        const genericsSet = new Set(generics);
        let progress = true;
        while (progress) {
            progress = false;
            for (const [interface_name, deps] of this.interface_map.entries()) {
                if (hoistable_interfaces.has(interface_name)) {
                    continue;
                }
                let can_hoist = true;
                for (const dep of deps.type_deps) {
                    if (this.disallowed_types.has(dep)) {
                        this.disallowed_types.add(interface_name);
                        can_hoist = false;
                        break;
                    }
                    if (this.interface_map.has(dep) && !hoistable_interfaces.has(dep)) {
                        can_hoist = false;
                    }
                }
                for (const dep of deps.value_deps) {
                    if (!this.isAllowedReference(dep)) {
                        this.disallowed_types.add(interface_name);
                        can_hoist = false;
                        break;
                    }
                }
                if (can_hoist) {
                    hoistable_interfaces.set(interface_name, deps.node);
                    progress = true;
                }
            }
        }
        let hoistedPropsUsesGenerics = false;
        if (this.props_interface.name === '$$ComponentProps') {
            if (this.hoistAllPublicTypes) {
                const can_hoist = [...this.props_interface.type_deps].every((dep) => genericsSet.has(dep) ||
                    (!this.disallowed_types.has(dep) &&
                        (!this.interface_map.has(dep) || hoistable_interfaces.has(dep)))) &&
                    [...this.props_interface.value_deps].every((dep) => this.isAllowedReference(dep));
                if (can_hoist) {
                    hoistable_interfaces.set(this.props_interface.name, this.props_interface.node);
                    hoistedPropsUsesGenerics =
                        generics.length > 0 &&
                            [...this.props_interface.type_deps].some((dep) => genericsSet.has(dep));
                }
            }
            else {
                const can_hoist = [
                    ...this.props_interface.type_deps,
                    ...this.props_interface.value_deps
                ].every((dep) => {
                    return !this.disallowed_types.has(dep) && this.isAllowedReference(dep);
                });
                if (can_hoist) {
                    hoistable_interfaces.set(this.props_interface.name, this.props_interface.node);
                }
            }
        }
        return { hoistable_interfaces, hoistedPropsUsesGenerics };
    }
    /**
     * Computes which interfaces/types will be hoisted, before mutating `str`.
     */
    computeHoistable(generics, alreadyMovedNames) {
        if (alreadyMovedNames) {
            for (const name of alreadyMovedNames) {
                this.hoisted_names.add(name);
            }
        }
        if (!this.hoistAllPublicTypes && !this.props_interface.name) {
            return { hoistable: undefined, hoistedPropsUsesGenerics: false };
        }
        for (const generic of generics) {
            this.disallowed_types.add(generic);
        }
        const { hoistable_interfaces, hoistedPropsUsesGenerics } = this.determineHoistableInterfaces(generics);
        const shouldHoist = (this.props_interface.name !== '' &&
            hoistable_interfaces.has(this.props_interface.name)) ||
            (this.hoistAllPublicTypes &&
                [...this.public_type_roots].some((root) => hoistable_interfaces.has(root)));
        if (!shouldHoist) {
            return { hoistable: undefined, hoistedPropsUsesGenerics: false };
        }
        for (const name of hoistable_interfaces.keys()) {
            this.hoisted_names.add(name);
        }
        return { hoistable: hoistable_interfaces, hoistedPropsUsesGenerics };
    }
    /**
     * Moves the previously computed hoistable interfaces/types to the top of the script.
     */
    moveComputedHoistable(hoistable, str, astOffset, scriptStart, alreadyMovedNodes) {
        if (!hoistable)
            return;
        for (const [name, node] of hoistable) {
            if (alreadyMovedNodes === null || alreadyMovedNodes === void 0 ? void 0 : alreadyMovedNodes.has(node)) {
                continue;
            }
            let pos = node.pos + astOffset;
            if (name !== '$$ComponentProps') {
                // node.pos includes preceeding whitespace, which could mean we accidentally also move stuff appended to a previous node
                if (str.original[pos] === '\r') {
                    pos++;
                }
                if (/\s/.test(str.original[pos])) {
                    pos++;
                }
                // not a `;`, TS would see it as the end of an import without a semicolon
                str.prependRight(pos, '\n');
                str.appendLeft(node.end + astOffset, ';');
            }
            str.move(pos, node.end + astOffset, scriptStart);
        }
        return hoistable;
    }
    collectTypeParameterDependencies(typeParameters, type_dependencies, value_dependencies, generics, root_type_name) {
        typeParameters.forEach((tp) => {
            if (tp.constraint) {
                this.collectTypeDependencies(tp.constraint, type_dependencies, value_dependencies, generics, root_type_name);
            }
            if (tp.default) {
                this.collectTypeDependencies(tp.default, type_dependencies, value_dependencies, generics, root_type_name);
            }
        });
    }
    isAllowedReference(reference) {
        return !(this.disallowed_values.has(reference) ||
            reference === '$$props' ||
            reference === '$$restProps' ||
            reference === '$$slots' ||
            // could be a $store reference
            (reference[0] === '$' &&
                reference[1] !== '$' &&
                this.disallowed_values.has(reference.slice(1))));
    }
    /**
     * Collects type and value dependencies from a given TypeNode.
     */
    collectTypeDependencies(type_node, type_dependencies, value_dependencies, generics, root_type_name) {
        const walk = (node, localGenerics) => {
            var _a;
            if (this.ts.isTypeReferenceNode(node)) {
                const type_name = this.getEntityNameRoot(node.typeName);
                const self_reference = type_name === root_type_name;
                if (!self_reference && !localGenerics.includes(type_name)) {
                    type_dependencies.add(type_name);
                }
            }
            else if (this.ts.isTypeQueryNode(node)) {
                // Handle 'typeof' expressions: e.g., foo: typeof bar
                value_dependencies.add(this.getEntityNameRoot(node.exprName));
            }
            else if (this.hoistAllPublicTypes && this.ts.isComputedPropertyName(node)) {
                const collectExprIdentifiers = (expr) => {
                    if (this.ts.isIdentifier(expr)) {
                        if (!this.ts.isPropertyAccessExpression(expr.parent) ||
                            expr.parent.expression === expr) {
                            value_dependencies.add(expr.text);
                        }
                    }
                    this.ts.forEachChild(expr, collectExprIdentifiers);
                };
                collectExprIdentifiers(node.expression);
                return;
            }
            else if (this.hoistAllPublicTypes &&
                (node.kind === this.ts.SyntaxKind.FunctionType ||
                    node.kind === this.ts.SyntaxKind.ConstructorType ||
                    node.kind === this.ts.SyntaxKind.MethodSignature ||
                    node.kind === this.ts.SyntaxKind.CallSignature ||
                    node.kind === this.ts.SyntaxKind.ConstructSignature)) {
                const sig = node;
                if ((_a = sig.typeParameters) === null || _a === void 0 ? void 0 : _a.length) {
                    const nextGenerics = [
                        ...localGenerics,
                        ...sig.typeParameters.map((p) => p.name.text)
                    ];
                    this.ts.forEachChild(node, (child) => walk(child, nextGenerics));
                    return;
                }
            }
            else if (this.hoistAllPublicTypes && node.kind === this.ts.SyntaxKind.MappedType) {
                const mapped = node;
                const paramName = mapped.typeParameter.name.text;
                if (mapped.typeParameter.constraint) {
                    walk(mapped.typeParameter.constraint, localGenerics);
                }
                const nextGenerics = [...localGenerics, paramName];
                if (mapped.nameType) {
                    walk(mapped.nameType, nextGenerics);
                }
                if (mapped.type) {
                    walk(mapped.type, nextGenerics);
                }
                return;
            }
            else if (this.hoistAllPublicTypes &&
                node.kind === this.ts.SyntaxKind.ConditionalType) {
                const cond = node;
                walk(cond.checkType, localGenerics);
                const inferred = [];
                const collectInfer = (n) => {
                    if (n.kind === this.ts.SyntaxKind.InferType) {
                        inferred.push(n.typeParameter.name.text);
                    }
                    this.ts.forEachChild(n, collectInfer);
                };
                collectInfer(cond.extendsType);
                walk(cond.extendsType, localGenerics);
                walk(cond.trueType, inferred.length ? [...localGenerics, ...inferred] : localGenerics);
                walk(cond.falseType, localGenerics);
                return;
            }
            this.ts.forEachChild(node, (child) => walk(child, localGenerics));
        };
        walk(type_node, generics);
    }
    /**
     * Retrieves the top-level variable/namespace of an EntityName (handles nested names).
     * ex: `foo.bar.baz` -> `foo`
     * @param entity_name The EntityName to extract text from.
     * @returns The top-level name as a string.
     */
    getEntityNameRoot(entity_name) {
        if (this.ts.isIdentifier(entity_name)) {
            return entity_name.text;
        }
        else {
            return this.getEntityNameRoot(entity_name.left);
        }
    }
}

function is$$PropsDeclaration(ts, node) {
    return isInterfaceOrTypeDeclaration(ts, node) && node.name.text === '$$Props';
}
class ExportedNames {
    constructor(ts, str, astOffset, basename, isTsFile, isSvelte5Plus, isRunes, emitJsDoc, spanMapGenerator) {
        this.ts = ts;
        this.str = str;
        this.astOffset = astOffset;
        this.basename = basename;
        this.isTsFile = isTsFile;
        this.isSvelte5Plus = isSvelte5Plus;
        this.isRunes = isRunes;
        this.emitJsDoc = emitJsDoc;
        this.spanMapGenerator = spanMapGenerator;
        this.usesAccessors = false;
        /**
         * Uses the `$$Props` type
         */
        this.uses$$Props = false;
        /**
         * Component contains globals that have a rune name
         */
        this.hasRunesGlobals = false;
        /**
         * The `$props()` rune's type info as a string, if it exists.
         * If using TS, this returns the generic string, if using JS, returns the `@type {..}` string.
         */
        this.$props = {
            /** The JSDoc type; not set when TS type exists */
            comment: '',
            /** The TS type */
            type: '',
            /** The AST type node of the `$props()` annotation, if user-annotated */
            typeNode: undefined,
            /** Deferred inline `$props()` declaration for generic hoisting in content-mapper mode */
            inlineVarDecl: undefined,
            /** Deferred untyped `$props()` alias for hoisting in content-mapper mode */
            untypedProps: undefined,
            /** Generic references appended to `$$ComponentProps` when hoisted with component generics */
            genericRefs: '',
            /** Original start of `type` or `comment`, if it's the user's */
            start: undefined,
            bindings: []
        };
        /** Map of all props and exports. Exposing it publicly is no longer necessary for runes mode */
        this.exports = new Map();
        this.possibleExports = new Map();
        this.functionDeclarations = new Map();
        this.variableDeclarations = new Map();
        this.synthesizedStaticTypes = new Map();
        this.doneDeclarationTransformation = new Set();
        /** Name → original start of the name */
        this.getters = new Map();
        this.hoistableInterfaces = new HoistableInterfaces(ts, !!spanMapGenerator);
    }
    /**
     * Emits a Kit type annotation (e.g. `: import('./$types.js').PageData`) either as a
     * JSDoc @type comment (for JS files in emitJsDoc mode) or as a TS type annotation
     * wrapped in ignore comments.
     */
    emitKitType(kitType, nameStart, nameEnd) {
        if (!kitType)
            return;
        if (this.emitJsDoc && !this.isTsFile) {
            const kitTypeRef = kitType.slice(2); // strip leading ": "
            preprendStr(this.str, nameStart, `/** @type {${kitTypeRef}} */ `);
        }
        else {
            preprendStr(this.str, nameEnd, surroundWithIgnoreComments(kitType));
        }
    }
    handleVariableStatement(node, parent) {
        const exportModifier = findExportKeyword(this.ts, node);
        const isConst = node.declarationList.flags === this.ts.NodeFlags.Const;
        if (this.spanMapGenerator && this.ts.isSourceFile(parent)) {
            for (const decl of node.declarationList.declarations) {
                if (this.ts.isIdentifier(decl.name)) {
                    this.variableDeclarations.set(decl.name.text, { decl, isConst });
                }
            }
        }
        if (exportModifier) {
            const isLet = node.declarationList.flags === this.ts.NodeFlags.Let;
            this.handleExportedVariableDeclarationList(node.declarationList, (_, ...args) => this.addExportForBindingPattern(...args));
            if (isLet) {
                this.propTypeAssertToUserDefined(node.declarationList);
            }
            else if (isConst) {
                node.declarationList.forEachChild((n) => {
                    if (this.ts.isVariableDeclaration(n) && this.ts.isIdentifier(n.name)) {
                        this.addGetter(n.name);
                        const type = n.type || this.ts.getJSDocType(n);
                        const isKitExport = internalHelpers.isKitRouteFile(this.basename) &&
                            n.name.getText() === 'snapshot';
                        if (isKitExport && !type && this.spanMapGenerator) {
                            this.variableDeclarations.set(n.name.text, {
                                decl: n,
                                isConst: true,
                                kitSnapshot: true
                            });
                        }
                        // TS types are not allowed in JS files, but TS will still pick it up and the ignore comment will filter out the error
                        const kitType = isKitExport && !type ? `: import('./$types.js').Snapshot` : '';
                        this.emitKitType(kitType, n.name.getStart() + this.astOffset, n.name.end + this.astOffset);
                    }
                });
            }
            this.removeExport(exportModifier.getStart(), exportModifier.end);
        }
        else if (this.ts.isSourceFile(parent)) {
            this.handleExportedVariableDeclarationList(node.declarationList, this.addPossibleExport.bind(this));
            for (const declaration of node.declarationList.declarations) {
                if (declaration.initializer !== undefined &&
                    this.ts.isCallExpression(declaration.initializer) &&
                    declaration.initializer.expression.getText() === '$props') {
                    // @ts-expect-error TS is too stupid to narrow this properly
                    this.handle$propsRune(declaration);
                    break;
                }
            }
        }
    }
    handleFunctionDeclaration(node, parent) {
        if (this.spanMapGenerator && this.ts.isSourceFile(parent) && node.name) {
            const existing = this.functionDeclarations.get(node.name.text);
            if (existing) {
                existing.push(node);
            }
            else {
                this.functionDeclarations.set(node.name.text, [node]);
            }
        }
        this.handleExportFunctionOrClass(node);
    }
    handleExportFunctionOrClass(node) {
        const exportModifier = findExportKeyword(this.ts, node);
        if (!exportModifier) {
            return;
        }
        this.removeExport(exportModifier.getStart(), exportModifier.end);
        this.addGetter(node.name);
        // Can't export default here
        if (node.name && !this.exports.has(node.name.text)) {
            this.addExport(node.name, false);
        }
    }
    handleExportDeclaration(node) {
        const { exportClause } = node;
        if (this.ts.isNamedExports(exportClause)) {
            for (const ne of exportClause.elements) {
                if (ne.propertyName) {
                    this.addExport(ne.propertyName, false, ne.name, undefined, undefined, true);
                }
                else {
                    this.addExport(ne.name, false, undefined, undefined, undefined, true);
                }
            }
            //we can remove entire statement
            this.removeExport(node.getStart(), node.end);
        }
    }
    handle$propsRune(node) {
        var _a, _b;
        const bindingLocalNames = [];
        // Check if the $props() rune uses $bindable()
        if (this.ts.isObjectBindingPattern(node.name)) {
            for (const element of node.name.elements) {
                if (this.ts.isIdentifier(element.name) &&
                    (!element.propertyName || this.ts.isIdentifier(element.propertyName)) &&
                    !element.dotDotDotToken) {
                    const name = element.propertyName
                        ? element.propertyName.text
                        : element.name.text;
                    if (element.initializer) {
                        let call = element.initializer;
                        // if it's an as expression we need to check wether the as
                        // expression expression is a call
                        if (this.ts.isAsExpression(call)) {
                            call = call.expression;
                        }
                        if (this.ts.isCallExpression(call) &&
                            this.ts.isIdentifier(call.expression)) {
                            if (call.expression.text === '$bindable') {
                                this.$props.bindings.push(name);
                                bindingLocalNames.push(element.name.text);
                            }
                        }
                    }
                }
            }
        }
        if (bindingLocalNames.length > 0) {
            this.str.appendLeft(node.end + this.astOffset, surroundWithIgnoreComments(';' + bindingLocalNames.map((prop) => prop + ';').join('')));
        }
        // Easy mode: User uses TypeScript and typed the $props() rune
        if (node.type) {
            // Leave invalid JS annotations in place for TypeScript to diagnose at source.
            if (!this.isTsFile && ((_a = this.spanMapGenerator) === null || _a === void 0 ? void 0 : _a.declarationMode))
                return;
            this.hoistableInterfaces.analyze$propsRune(node);
            const props_type = node.type;
            this.$props.typeNode = props_type;
            const type_name = props_type.getText();
            if (this.ts.isTypeReferenceNode(props_type)) {
                this.$props.type = type_name;
                this.$props.start = this.startOf(props_type);
            }
            else {
                // Create a virtual type alias for the unnamed generic and reuse it for the props return type
                // so that rename, find references etc works seamlessly across components
                this.$props.type = '$$ComponentProps';
                if (this.spanMapGenerator) {
                    this.$props.inlineVarDecl = node;
                }
                else {
                    this.emitInlinePropsAlias(node, props_type, '', '');
                }
            }
            return;
        }
        // Hard mode: User uses JSDoc or didn't type the $props() rune
        if (!this.isTsFile) {
            const text = node.getSourceFile().getFullText();
            let start = -1;
            let comment;
            // reverse because we want to look at the last comment before the node first
            for (const c of [
                ...(this.ts.getLeadingCommentRanges(text, node.pos) || [])
            ].reverse()) {
                const potential_match = text.substring(c.pos, c.end);
                if (/@type\b/.test(potential_match)) {
                    comment = potential_match;
                    start = c.pos + this.astOffset;
                    break;
                }
            }
            if (!comment) {
                for (const c of [
                    ...(this.ts.getLeadingCommentRanges(text, node.parent.pos) || []).reverse()
                ]) {
                    const potential_match = text.substring(c.pos, c.end);
                    if (/@type\b/.test(potential_match)) {
                        comment = potential_match;
                        start = c.pos + this.astOffset;
                        break;
                    }
                }
            }
            if (comment && /\/\*\*[^@]*?@type\s*{\s*{.*}\s*}\s*\*\//.test(comment)) {
                // Create a virtual type alias for the unnamed generic and reuse it for the props return type
                // so that rename, find references etc works seamlessly across components
                this.$props.comment = '/** @type {$$ComponentProps} */';
                const type_start = this.str.original.indexOf('@type', start);
                this.str.overwrite(type_start, type_start + 5, '@typedef');
                const end = this.str.original.indexOf('*/', start);
                this.str.overwrite(end, end + 2, ' $$ComponentProps */' + this.$props.comment);
            }
            else {
                // Complex comment or simple `@type {AType}` comment which we just use as-is.
                // For the former this means things like rename won't work properly across components.
                this.$props.comment = comment || '';
                this.$props.start = comment ? start : undefined;
            }
        }
        if (this.$props.comment) {
            // User uses JsDoc
            return;
        }
        // Do a best-effort to extract the props from the object literal
        let propsStr = '';
        let withUnknown = false;
        let props = [];
        const untypedValueDeps = [];
        const untypedTypeNodes = [];
        const isKitRouteFile = internalHelpers.isKitRouteFile(this.basename);
        const isKitLayoutFile = isKitRouteFile && this.basename.includes('layout');
        if (this.ts.isObjectBindingPattern(node.name)) {
            for (const element of node.name.elements) {
                if (!this.ts.isIdentifier(element.name) ||
                    (element.propertyName && !this.ts.isIdentifier(element.propertyName)) ||
                    !!element.dotDotDotToken) {
                    withUnknown = true;
                }
                else {
                    const nameNode = (_b = element.propertyName) !== null && _b !== void 0 ? _b : element.name;
                    const name = nameNode.text;
                    // the prop names of the generated props type are copies
                    const propName = this.copy(name, this.startOf(nameNode));
                    if (isKitRouteFile) {
                        // TODO once we know we can assume SvelteKit 2.16+, simplify this to always using LayoutProps/PageProps
                        if (name === 'data') {
                            props.push(`data: import('./$types.js').${isKitLayoutFile ? 'LayoutData' : 'PageData'}`);
                        }
                        if (name === 'form' && !isKitLayoutFile) {
                            props.push(`form: import('./$types.js').ActionData`);
                        }
                        if (name === 'params') {
                            props.push(`params: import('./$types.js').${isKitLayoutFile ? 'LayoutProps' : 'PageProps'}['params']`);
                        }
                    }
                    else if (isKitErrorFile(this.basename)) {
                        if (name === 'error') {
                            props.push(`error: App.Error`);
                        }
                    }
                    else if (element.initializer) {
                        const initializer = this.ts.isCallExpression(element.initializer) &&
                            this.ts.isIdentifier(element.initializer.expression) &&
                            element.initializer.expression.text === '$bindable'
                            ? element.initializer.arguments[0]
                            : element.initializer;
                        const type = !initializer
                            ? 'any'
                            : this.ts.isAsExpression(initializer)
                                ? (untypedTypeNodes.push(initializer.type),
                                    initializer.type.getText())
                                : this.ts.isStringLiteral(initializer)
                                    ? 'string'
                                    : this.ts.isNumericLiteral(initializer)
                                        ? 'number'
                                        : initializer.kind === this.ts.SyntaxKind.TrueKeyword ||
                                            initializer.kind === this.ts.SyntaxKind.FalseKeyword
                                            ? 'boolean'
                                            : this.ts.isIdentifier(initializer) &&
                                                initializer.text !== 'undefined'
                                                ? (untypedValueDeps.push(initializer.text),
                                                    `typeof ${initializer.text}`)
                                                : this.ts.isArrowFunction(initializer)
                                                    ? 'Function'
                                                    : this.ts.isObjectLiteralExpression(initializer)
                                                        ? 'Record<string, any>'
                                                        : this.ts.isArrayLiteralExpression(initializer)
                                                            ? 'any[]'
                                                            : 'any';
                        props.push(`${propName}?: ${type}`);
                    }
                    else {
                        props.push(`${propName}: any`);
                    }
                }
            }
            if (isKitLayoutFile) {
                props.push(`children: import('svelte').Snippet`);
            }
            if (props.length > 0) {
                propsStr =
                    `{ ${props.join(', ')} }` + (withUnknown ? ' & Record<string, any>' : '');
            }
            else if (withUnknown) {
                propsStr = 'Record<string, any>';
            }
            else {
                propsStr = 'Record<string, never>';
            }
        }
        else {
            propsStr = 'Record<string, any>';
        }
        // Create a virtual type alias for the unnamed generic and reuse it for the props return type
        // so that rename, find references etc works seamlessly across components.
        // The alias is always declared, because the props return type refers to it. The variable is only
        // annotated with it if props were found: `let props = $props()` stays `any`, and names that a
        // SvelteKit route file doesn't type aren't errors.
        const annotate = props.length > 0 || withUnknown;
        if (this.isTsFile) {
            this.$props.type = '$$ComponentProps';
            if (this.spanMapGenerator) {
                this.$props.untypedProps = {
                    node,
                    propsStr,
                    annotate,
                    valueDeps: untypedValueDeps,
                    typeNodes: untypedTypeNodes
                };
            }
            else {
                preprendStr(this.str, this.getInsertPosForComponentProps(node), surroundWithIgnoreComments(`;type $$ComponentProps = ${propsStr};`));
                if (annotate) {
                    preprendStr(this.str, node.name.end + this.astOffset, `: ${this.$props.type}`);
                }
            }
        }
        else {
            this.$props.comment = '/** @type {$$ComponentProps} */';
            preprendStr(this.str, node.pos + this.astOffset, `/** @typedef {${propsStr}} $$ComponentProps */${annotate ? this.$props.comment : ''}`);
        }
    }
    getInsertPosForComponentProps(node) {
        // Prevent the insertion being moved with import declarations.
        const tsAst = node.getSourceFile();
        const index = tsAst.statements.indexOf(node.parent.parent);
        if (index > 0) {
            const previousStatement = tsAst.statements[index - 1];
            if (this.ts.isImportDeclaration(previousStatement)) {
                return nextLineOrNonWhitespace(this.ts, this.str.original, previousStatement.end + this.astOffset);
            }
        }
        return node.parent.pos + this.astOffset;
    }
    removeExport(start, end) {
        const exportStart = this.str.original.indexOf('export', start + this.astOffset);
        const exportEnd = exportStart + (end - start);
        this.str.remove(exportStart, exportEnd);
    }
    /**
     * Appends `prop = __sveltets_2_any();prop;`  to given declaration in order to
     * trick TS into widening the type. Else for example `let foo: string | undefined = undefined`
     * is narrowed to `undefined` by TS.
     */
    propTypeAssertToUserDefined(node) {
        if (this.doneDeclarationTransformation.has(node)) {
            return;
        }
        const handleTypeAssertion = (declaration) => {
            const identifier = declaration.name;
            const tsType = declaration.type;
            const jsDocType = this.ts.getJSDocType(declaration);
            const type = tsType || jsDocType;
            const name = identifier.getText();
            const isKitExport = internalHelpers.isKitRouteFile(this.basename) &&
                (name === 'data' || name === 'form' || name === 'snapshot');
            // TS types are not allowed in JS files, but TS will still pick it up and the ignore comment will filter out the error
            const kitType = isKitExport && !type
                ? `: import('./$types.js').${name === 'data'
                    ? this.basename.includes('layout')
                        ? 'LayoutData'
                        : 'PageData'
                    : name === 'form'
                        ? 'ActionData'
                        : 'Snapshot'}`
                : '';
            const nameEnd = identifier.end + this.astOffset;
            const end = declaration.end + this.astOffset;
            if (this.ts.isIdentifier(identifier) &&
                // Ensure initialization for proper control flow and to avoid "possibly undefined" type errors.
                // Also ensure prop is typed as any with a type annotation in TS strict mode
                (!declaration.initializer ||
                    // Widen the type, else it's narrowed to the initializer
                    type ||
                    // Edge case: TS infers `export let bla = false` to type `false`.
                    // prevent that by adding the any-wrap in this case, too.
                    (!type &&
                        [this.ts.SyntaxKind.FalseKeyword, this.ts.SyntaxKind.TrueKeyword].includes(declaration.initializer.kind)))) {
                const name = identifier.getText();
                if (nameEnd === end) {
                    if (kitType && this.emitJsDoc && !this.isTsFile) {
                        const kitTypeRef = kitType.slice(2);
                        const nameStart = identifier.getStart() + this.astOffset;
                        preprendStr(this.str, nameStart, `/** @type {${kitTypeRef}} */ `);
                    }
                    preprendStr(this.str, end, surroundWithIgnoreComments(`${(this.isTsFile || !this.emitJsDoc) && kitType ? kitType : ''};${name} = __sveltets_2_any();${name};`));
                }
                else {
                    this.emitKitType(kitType, identifier.getStart() + this.astOffset, nameEnd);
                    preprendStr(this.str, end, surroundWithIgnoreComments(`;${name} = __sveltets_2_any();${name};`));
                }
            }
            else {
                this.emitKitType(kitType, identifier.getStart() + this.astOffset, nameEnd);
            }
        };
        const findComma = (target) => target.getChildren().filter((child) => child.kind === this.ts.SyntaxKind.CommaToken);
        const splitDeclaration = () => {
            const commas = node
                .getChildren()
                .filter((child) => child.kind === this.ts.SyntaxKind.SyntaxList)
                .map(findComma)
                .reduce((current, previous) => [...current, ...previous], []);
            commas.forEach((comma) => {
                const start = comma.getStart() + this.astOffset;
                const end = comma.getEnd() + this.astOffset;
                overwriteStr(this.str, start, end, ';let ');
            });
        };
        for (const declaration of node.declarations) {
            handleTypeAssertion(declaration);
        }
        // need to be append after the type assert treatment
        splitDeclaration();
        this.doneDeclarationTransformation.add(node);
    }
    handleExportedVariableDeclarationList(list, add) {
        const isLet = list.flags === this.ts.NodeFlags.Let;
        this.ts.forEachChild(list, (node) => {
            if (this.ts.isVariableDeclaration(node)) {
                if (this.ts.isIdentifier(node.name)) {
                    add(list, node.name, isLet, node.name, node.type, !node.initializer);
                }
                else if (this.ts.isObjectBindingPattern(node.name) ||
                    this.ts.isArrayBindingPattern(node.name)) {
                    this.ts.forEachChild(node.name, (element) => {
                        if (this.ts.isBindingElement(element)) {
                            add(list, element.name, isLet);
                        }
                    });
                }
            }
        });
    }
    addGetter(node) {
        if (!node) {
            return;
        }
        this.getters.set(node.text, node.getStart() + this.astOffset);
    }
    /** `text`, a copy of the original text at `originalStart`, mapped there in declaration mode */
    copy(text, originalStart) {
        return mapCopy(this.spanMapGenerator, text, originalStart);
    }
    /** Like `copy`, but without `@import` tags: those are hoisted, a copy would import twice */
    copyComment(text, originalStart) {
        var _a;
        if (originalStart === undefined || !((_a = this.hoistedJsDocImports) === null || _a === void 0 ? void 0 : _a.length)) {
            return this.copy(text, originalStart);
        }
        let result = '';
        let offset = originalStart;
        for (const [start, end] of this.hoistedJsDocImports) {
            if (start < offset || end > originalStart + text.length)
                continue;
            result += this.copy(text.slice(offset - originalStart, start - originalStart), offset);
            offset = end;
        }
        return result + this.copy(text.slice(offset - originalStart), offset);
    }
    createClassGetters(generics = '') {
        if (this.isRunesMode()) {
            // In runes mode, exports are no longer part of props
            return Array.from(this.getters)
                .map(([name, start]) => `\n    get ${this.copy(name, start)}() { return ${internalHelpers.renderName}${generics}().exports.${name} }`)
                .join('');
        }
        else {
            return Array.from(this.getters)
                .map(([name, start]) => 
            // getters are const/classes/functions, which are always defined.
            // We have to remove the `| undefined` from the type here because it was necessary to
            // be added in a previous step so people are not expected to provide these as props.
            `\n    get ${this.copy(name, start)}() { return __sveltets_2_nonNullable(this.$$prop_def.${name}) }`)
                .join('');
        }
    }
    createClassAccessors() {
        const accessors = [];
        for (const value of this.exports.values()) {
            if (this.getters.has(value.identifierText)) {
                continue;
            }
            accessors.push([value.identifierText, value.nameStart]);
        }
        return accessors
            .map(([name, start]) => `\n    get ${this.copy(name, start)}() { return this.$$prop_def.${name} }` +
            `\n    /**accessor*/\n    set ${this.copy(name, start)}(_) {}`)
            .join('');
    }
    /**
     * Marks a top level declaration as a possible export
     * which could be exported through `export { .. }` later.
     */
    addPossibleExport(declaration, name, isLet, target = null, type = null, required = false) {
        if (!this.ts.isIdentifier(name)) {
            return;
        }
        if (target && this.ts.isIdentifier(target)) {
            const doc = this.getDoc(target);
            this.possibleExports.set(name.text, {
                declaration,
                isLet,
                type: type === null || type === void 0 ? void 0 : type.getText(),
                typeNode: type !== null && type !== void 0 ? type : undefined,
                identifierText: target.text,
                required,
                doc: doc === null || doc === void 0 ? void 0 : doc.text,
                nameStart: this.startOf(target),
                typeStart: this.startOf(type),
                docStart: doc === null || doc === void 0 ? void 0 : doc.start
            });
        }
        else {
            this.possibleExports.set(name.text, {
                declaration,
                isLet
            });
        }
    }
    /**
     * Adds export to map
     */
    addExport(name, isLet, target = null, type = null, required = false, isNamedExport = false) {
        var _a;
        const existingDeclaration = this.possibleExports.get(name.text);
        if (target) {
            const doc = this.getDoc(target);
            const typeText = type === null || type === void 0 ? void 0 : type.getText();
            this.exports.set(name.text, {
                isLet: isLet || (existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.isLet),
                type: typeText || (existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.type),
                typeNode: type || (existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.typeNode),
                identifierText: target.text,
                required: required || (existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.required),
                doc: (doc === null || doc === void 0 ? void 0 : doc.text) || (existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.doc),
                isNamedExport,
                nameStart: this.startOf(target),
                typeStart: typeText ? this.startOf(type) : existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.typeStart,
                docStart: (doc === null || doc === void 0 ? void 0 : doc.text) ? doc.start : existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.docStart
            });
        }
        else {
            this.exports.set(name.text, {
                isLet: isLet || (existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.isLet),
                type: existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.type,
                typeNode: existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.typeNode,
                required: existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.required,
                doc: existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.doc,
                isNamedExport,
                // `export { name }`: the declaration if it's known, else the name in the export
                nameStart: (_a = existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.nameStart) !== null && _a !== void 0 ? _a : this.startOf(name),
                typeStart: existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.typeStart,
                docStart: existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.docStart
            });
        }
        if (existingDeclaration === null || existingDeclaration === void 0 ? void 0 : existingDeclaration.isLet) {
            this.propTypeAssertToUserDefined(existingDeclaration.declaration);
        }
    }
    addExportForBindingPattern(name, isLet, target = null, type = null, required = false) {
        if (this.ts.isIdentifier(name)) {
            if (!target || this.ts.isIdentifier(target)) {
                this.addExport(name, isLet, target, type, required);
            }
            return;
        }
        name.elements.forEach((child) => {
            // Skip array binding holes (`[a, , c]`), which have no `name`.
            if (this.ts.isOmittedExpression(child)) {
                return;
            }
            this.addExportForBindingPattern(child.name, isLet, undefined, type, required);
        });
    }
    getDoc(target) {
        var _a, _b;
        let doc = undefined;
        // Traverse `a` one up. If the declaration is part of a declaration list,
        // the comment is at this point already
        const variableDeclaration = target === null || target === void 0 ? void 0 : target.parent;
        // Traverse `a` up to `export let a`
        const exportExpr = (_b = (_a = target === null || target === void 0 ? void 0 : target.parent) === null || _a === void 0 ? void 0 : _a.parent) === null || _b === void 0 ? void 0 : _b.parent;
        if (variableDeclaration) {
            doc = getLastLeadingDocComment(this.ts, variableDeclaration);
        }
        if (exportExpr && !(doc === null || doc === void 0 ? void 0 : doc.text)) {
            doc = getLastLeadingDocComment(this.ts, exportExpr);
        }
        return doc && { text: doc.text, start: doc.pos + this.astOffset };
    }
    /** Original start of a node of the instance script */
    startOf(node) {
        return node ? node.getStart() + this.astOffset : undefined;
    }
    /**
     * Creates a string from the collected props
     *
     * @param uses$$propsOr$$restProps whether the file references the $$props or $$restProps variable
     */
    createPropsStr(uses$$propsOr$$restProps) {
        const names = Array.from(this.exports.entries());
        if (this.isRunesMode()) {
            if (this.$props.type) {
                return ('{} as any as ' +
                    this.copy(this.$props.type, this.$props.start) +
                    this.$props.genericRefs);
            }
            if (this.$props.comment) {
                return this.copyComment(this.$props.comment, this.$props.start) + '({})';
            }
            // Necessary, because {} roughly equals to any
            return this.isTsFile
                ? '{} as Record<string, never>'
                : '/** @type {Record<string, never>} */ ({})';
        }
        if (this.uses$$Props) {
            const lets = names.filter(([, { isLet }]) => isLet);
            const others = names.filter(([, { isLet }]) => !isLet);
            // - The check if $$Props is assignable to exports is necessary to make sure no extraneous props
            //   are defined and that no props are required that should be optional
            // - The check if exports are assignable to $$Props is not done because a component should be allowed
            //   to use less props than defined (it just ignores them)
            // - __sveltets_2_ensureRightProps needs to be declared in a way that doesn't affect the type result of props
            // - errors of the check are reported at its argument, place them at the $$Props declaration
            const propsArgument = this.$$propsNameRange
                ? mapGenerated(this.spanMapGenerator, '__sveltets_2_any("") as $$Props', this.$$propsNameRange)
                : '__sveltets_2_any("") as $$Props';
            return ('{ ...__sveltets_2_ensureRightProps<{' +
                this.createReturnElementsType(lets).join(',') +
                `}>(${propsArgument})} as ` +
                // We add other exports of classes and functions here because
                // they need to appear in the props object in order to properly
                // type bind:xx but they are not needed to be part of $$Props
                (others.length
                    ? '{' + this.createReturnElementsType(others).join(',') + '} & '
                    : '') +
                '$$Props');
        }
        if (names.length === 0 && !uses$$propsOr$$restProps) {
            // Necessary, because {} roughly equals to any
            return this.isTsFile
                ? '{} as Record<string, never>'
                : '/** @type {Record<string, never>} */ ({})';
        }
        const dontAddTypeDef = !this.isTsFile || names.every(([_, value]) => !value.type && value.required);
        const returnElements = this.createReturnElements(names, dontAddTypeDef);
        if (dontAddTypeDef) {
            // Only `typeof` exports -> omit the `as {...}` completely.
            // If not TS, omit the types to not have a "cannot use types in jsx" error.
            return `{${returnElements.join(' , ')}}`;
        }
        const returnElementsType = this.createReturnElementsType(names);
        return `{${returnElements.join(' , ')}} as {${returnElementsType.join(', ')}}`;
    }
    hasNoProps() {
        if (this.isRunesMode()) {
            return !this.$props.type && !this.$props.comment;
        }
        const names = Array.from(this.exports.entries());
        return names.length === 0;
    }
    createBindingsStr() {
        if (this.isRunesMode()) {
            // will be just the empty strings for zero bindings, which is impossible to create a binding for, so it works out fine
            return `__sveltets_$$bindings('${this.$props.bindings.join("', '")}')`;
        }
        else {
            return '""';
        }
    }
    /**
     * In runes mode, exports are no longer part of props because you cannot `bind:` to them,
     * which is why we need a separate return type for them. In Svelte 5, the isomorphic component
     * needs them separate, too.
     */
    createExportsStr() {
        const names = Array.from(this.exports.entries());
        const others = names.filter(([, { isLet, isNamedExport }]) => !isLet || (this.isRunesMode() && isNamedExport));
        const needsAccessors = this.usesAccessors && names.length > 0 && !this.isRunesMode(); // runes mode doesn't support accessors
        if (this.isSvelte5Plus) {
            let str = '';
            if (others.length > 0 || this.isRunesMode() || needsAccessors) {
                const exports = needsAccessors ? names : others;
                if (others.length > 0 || needsAccessors) {
                    if (this.isTsFile) {
                        str +=
                            // Reference imports that have a type, else they are marked as unused if nothing in the component references them
                            `, exports: {${this.createReturnElements(this.isRunesMode() ? others : [], false, true)}} as any as { ` +
                                this.createReturnElementsType(exports, undefined, true).join(',') +
                                ' }';
                    }
                    else {
                        str += `, exports: /** @type {{${this.createReturnElementsType(exports, false, true)}}} */ ({})`;
                    }
                }
                else {
                    // Always add that, in TS5.5+ the type for Exports is infered to never when this is not present, which breaks types.
                    // Don't cast to `Record<string, never>` because that will break the union type we use elsewhere
                    str += ', exports: {}';
                }
                str += `, bindings: ${this.createBindingsStr()}`;
            }
            else {
                // always add that, in TS5.5+ the type for Exports is infered to never when this is not present, which breaks types
                str += `, exports: {}, bindings: ${this.createBindingsStr()}`;
            }
            return str;
        }
        return '';
    }
    createReturnElements(names, dontAddTypeDef, onlyTyped = false) {
        return names
            .map(([key, value]) => {
            if (onlyTyped && !value.type)
                return;
            // Important to not use shorthand props for rename functionality
            return `${dontAddTypeDef && value.doc ? `\n${this.copyComment(value.doc, value.docStart)}` : ''}${this.copy(value.identifierText || key, value.nameStart)}: ${key}`;
        })
            .filter(Boolean);
    }
    createReturnElementsType(names, addDoc = true, forceRequired = false) {
        return names.map(([key, value]) => {
            const identifier = `${value.doc && addDoc ? `\n${this.copyComment(value.doc, value.docStart)}` : ''}${this.copy(value.identifierText || key, value.nameStart)}${value.required || forceRequired ? '' : '?'}`;
            if (!value.type) {
                return `${identifier}: typeof ${key}`;
            }
            return `${identifier}: ${this.copy(value.type, value.typeStart)}`;
        });
    }
    createOptionalPropsArray() {
        if (this.isRunesMode()) {
            return [];
        }
        else {
            return Array.from(this.exports.entries())
                .filter(([_, entry]) => !entry.required)
                .map(([name, entry]) => `'${entry.identifierText || name}'`);
        }
    }
    getExportsMap() {
        return this.exports;
    }
    hasExports() {
        const names = Array.from(this.exports.entries());
        return this.usesAccessors ? names.length > 0 : names.some(([, { isLet }]) => !isLet);
    }
    hasPropsRune() {
        return this.isSvelte5Plus && !!(this.$props.type || this.$props.comment);
    }
    checkGlobalsForRunes(globals) {
        const runes = ['$state', '$derived', '$effect']; // no need to check for props, already handled through other means in here
        this.hasRunesGlobals =
            this.isSvelte5Plus && globals.some((global) => runes.includes(global));
    }
    enterRunesMode() {
        this.isRunes = true;
    }
    hasBindings() {
        return this.isRunesMode() && this.$props.bindings.length > 0;
    }
    createBindingsTypeStr() {
        if (this.isRunesMode()) {
            if (this.$props.bindings.length === 0) {
                return '""';
            }
            return this.$props.bindings.map((b) => JSON.stringify(b)).join(' | ');
        }
        return 'string';
    }
    /**
     * Registers all public export type dependencies with `hoistableInterfaces`
     * before hoisting is computed (content-mapper mode only).
     */
    registerPublicTypes(allowedGenerics) {
        var _a;
        if (!this.spanMapGenerator) {
            return;
        }
        if ((_a = this.$props.untypedProps) === null || _a === void 0 ? void 0 : _a.typeNodes.length) {
            this.hoistableInterfaces.addPublicTypeNodes(this.$props.untypedProps.typeNodes, allowedGenerics);
        }
        if (!this.isTsFile) {
            return;
        }
        for (const [key, value] of this.exports.entries()) {
            if (value.typeNode) {
                this.hoistableInterfaces.addPublicTypeNodes([value.typeNode], allowedGenerics);
            }
            else if (!value.type) {
                const synthesized = this.getSynthesizedStaticType(key, value);
                if (synthesized) {
                    for (const scope of synthesized.typeScopes) {
                        if (scope.typeNodes.length) {
                            this.hoistableInterfaces.addPublicTypeNodes(scope.typeNodes, [
                                ...allowedGenerics,
                                ...scope.localTypeParams
                            ]);
                        }
                    }
                }
            }
        }
    }
    /**
     * Emits the deferred inline `type $$ComponentProps<...> = ...` alias before hoisting moves it
     * (content-mapper mode only).
     */
    finalizeInlinePropsType(generics, hoistWithGenerics) {
        const node = this.$props.inlineVarDecl;
        const props_type = this.$props.typeNode;
        if (!node || !props_type) {
            return;
        }
        const defGenerics = hoistWithGenerics ? generics.toTypeAliasDefinitionString() : '';
        const refGenerics = hoistWithGenerics ? generics.toReferencesString() : '';
        this.$props.genericRefs = refGenerics;
        this.emitInlinePropsAlias(node, props_type, defGenerics, refGenerics);
    }
    emitInlinePropsAlias(node, props_type, defGenerics, refGenerics) {
        preprendStr(this.str, props_type.pos + this.astOffset, ` type ${this.$props.type}${defGenerics} = `);
        // not a `;`, TS would see it as the end of an import without a semicolon
        this.str.prependRight(props_type.pos + this.astOffset, '\n');
        this.str.appendLeft(props_type.end + this.astOffset, ';');
        this.str.move(props_type.pos + this.astOffset, props_type.end + this.astOffset, this.getInsertPosForComponentProps(node));
        this.str.appendRight(props_type.end + this.astOffset, 
        // so that semantic tokens ignore it, preventing an overlap of tokens
        surroundWithIgnoreComments(`${this.$props.type}${refGenerics}`));
    }
    /**
     * Emits the deferred untyped `type $$ComponentProps = ...` alias, hoisting it to `scriptStart`
     * when all its dependencies are allowed at module level (content-mapper mode only).
     */
    finalizeUntypedPropsType(scriptStart) {
        const untyped = this.$props.untypedProps;
        if (!untyped) {
            return;
        }
        const { node, propsStr, annotate, valueDeps, typeNodes } = untyped;
        // Untyped `$props()` emits a non-generic `type $$ComponentProps = ...`, so any
        // reference to a component generic cannot be hoisted without losing its type parameter.
        const canHoist = valueDeps.every((dep) => this.hoistableInterfaces.isAllowedReference(dep)) &&
            typeNodes.every((t) => this.hoistableInterfaces.canReferenceTypeNodeAtModuleLevel(t, []));
        if (canHoist) {
            this.str.prependLeft(scriptStart, surroundWithIgnoreComments(`\n;type $$ComponentProps = ${propsStr};`));
            this.hoistableInterfaces.markHoisted('$$ComponentProps');
        }
        else {
            preprendStr(this.str, this.getInsertPosForComponentProps(node), surroundWithIgnoreComments(`;type $$ComponentProps = ${propsStr};`));
        }
        if (annotate) {
            preprendStr(this.str, node.name.end + this.astOffset, `: ${this.$props.type}`);
        }
    }
    /**
     * Returns a module-level TypeScript type expression for the component's props if statically
     * knowable without inspecting `$$render()`, or `undefined` to fall back to inference.
     */
    getStaticPropsType(canHaveAnyProp, generics) {
        const allowedGenerics = generics.getReferences();
        if (this.isRunesMode()) {
            if (this.$props.type) {
                if (this.$props.type === '$$ComponentProps') {
                    if (!this.hoistableInterfaces.isHoisted('$$ComponentProps')) {
                        return undefined;
                    }
                    return `$$ComponentProps${this.$props.genericRefs}`;
                }
                if (this.$props.typeNode &&
                    this.hoistableInterfaces.canReferenceTypeNodeAtModuleLevel(this.$props.typeNode, allowedGenerics)) {
                    return this.copy(this.$props.type, this.$props.start);
                }
                return undefined;
            }
            if (this.$props.comment) {
                return undefined;
            }
            return 'Record<string, never>';
        }
        const names = Array.from(this.exports.entries());
        if (this.uses$$Props) {
            return undefined;
        }
        if (names.length === 0) {
            return canHaveAnyProp ? 'Record<string, any>' : 'Record<string, never>';
        }
        if (!this.isTsFile) {
            return undefined;
        }
        const propsObj = this.createStaticObjectType(names, allowedGenerics, false);
        if (!propsObj) {
            return undefined;
        }
        return canHaveAnyProp ? `${propsObj} & Record<string, any>` : propsObj;
    }
    /**
     * Returns a module-level TypeScript type expression for the component's instance exports if
     * statically knowable without inspecting `$$render()`, or `undefined` to fall back.
     */
    getStaticExportsType(generics) {
        const names = Array.from(this.exports.entries());
        const others = names.filter(([, { isLet, isNamedExport }]) => !isLet || (this.isRunesMode() && isNamedExport));
        const needsAccessors = this.usesAccessors && names.length > 0 && !this.isRunesMode();
        const targetExports = needsAccessors ? names : others;
        if (targetExports.length === 0) {
            return '{}';
        }
        if (!this.isTsFile) {
            return undefined;
        }
        return this.createStaticObjectType(targetExports, generics.getReferences(), true);
    }
    createStaticObjectType(entries, allowedGenerics, forceRequired) {
        const parts = [];
        for (const [key, value] of entries) {
            const identifier = `${value.doc ? `\n${this.copyComment(value.doc, value.docStart)}` : ''}${this.copy(value.identifierText || key, value.nameStart)}${value.required || forceRequired ? '' : '?'}`;
            if (value.type) {
                if (value.typeNode &&
                    !this.hoistableInterfaces.canReferenceTypeNodeAtModuleLevel(value.typeNode, allowedGenerics)) {
                    return undefined;
                }
                parts.push(`${identifier}: ${this.copy(value.type, value.typeStart)}`);
                continue;
            }
            const synthesized = this.getSynthesizedStaticType(key, value);
            if (!synthesized) {
                return undefined;
            }
            for (const scope of synthesized.typeScopes) {
                const scopedGenerics = scope.localTypeParams.length
                    ? [...allowedGenerics, ...scope.localTypeParams]
                    : allowedGenerics;
                if (!scope.typeNodes.every((n) => this.hoistableInterfaces.canReferenceTypeNodeAtModuleLevel(n, scopedGenerics))) {
                    return undefined;
                }
            }
            parts.push(`${identifier}: ${synthesized.type}`);
        }
        return `{ ${parts.join(', ')} }`;
    }
    getSynthesizedStaticType(key, value) {
        var _a;
        if (this.synthesizedStaticTypes.has(key)) {
            return this.synthesizedStaticTypes.get(key);
        }
        const computed = (_a = this.computeSynthesizedStaticType(key, value)) !== null && _a !== void 0 ? _a : null;
        this.synthesizedStaticTypes.set(key, computed);
        return computed;
    }
    computeSynthesizedStaticType(key, value) {
        const fnDecls = this.functionDeclarations.get(key);
        if (fnDecls === null || fnDecls === void 0 ? void 0 : fnDecls.length) {
            return this.synthesizeFunctionOverloadsType(fnDecls);
        }
        const varInfo = this.variableDeclarations.get(key);
        if (!varInfo) {
            return undefined;
        }
        if (varInfo.kitSnapshot) {
            return {
                type: `import('./$types.js').Snapshot`,
                typeScopes: []
            };
        }
        const initializer = varInfo.decl.initializer;
        if (!initializer) {
            return undefined;
        }
        if (varInfo.isConst) {
            if (this.ts.isArrowFunction(initializer) || this.ts.isFunctionExpression(initializer)) {
                return this.synthesizeSingleCallableType(initializer);
            }
            const constLiteral = this.synthesizeConstLiteralType(initializer);
            if (constLiteral) {
                return {
                    type: constLiteral,
                    typeScopes: []
                };
            }
        }
        else if (value.isLet) {
            const widened = this.synthesizeWidenedLiteralType(initializer);
            if (widened) {
                return {
                    type: widened,
                    typeScopes: []
                };
            }
        }
        return undefined;
    }
    synthesizeFunctionOverloadsType(decls) {
        const overloads = decls.filter((d) => !d.body);
        const signatures = overloads.length > 0 ? overloads : decls;
        if (signatures.length === 1) {
            return this.synthesizeSingleCallableType(signatures[0]);
        }
        const sigStrings = [];
        const typeScopes = [];
        for (const sig of signatures) {
            const built = this.buildCallableSignatureParts(sig);
            if (!built) {
                return undefined;
            }
            sigStrings.push(`${built.typeParams}(${built.params.join(', ')}): ${built.retType}`);
            typeScopes.push({
                typeNodes: built.typeNodes,
                localTypeParams: built.localTypeParams
            });
        }
        return {
            type: `{ ${sigStrings.join('; ')} }`,
            typeScopes
        };
    }
    synthesizeSingleCallableType(sig) {
        const built = this.buildCallableSignatureParts(sig);
        if (!built) {
            return undefined;
        }
        return {
            type: `${built.typeParams}(${built.params.join(', ')}) => ${built.retType}`,
            typeScopes: [
                {
                    typeNodes: built.typeNodes,
                    localTypeParams: built.localTypeParams
                }
            ]
        };
    }
    buildCallableSignatureParts(sig) {
        var _a;
        if (!sig.type) {
            return undefined;
        }
        const typeNodes = [sig.type];
        const localTypeParams = [];
        let typeParams = '';
        if ((_a = sig.typeParameters) === null || _a === void 0 ? void 0 : _a.length) {
            const tpParts = [];
            for (const tp of sig.typeParameters) {
                localTypeParams.push(tp.name.text);
                if (tp.constraint) {
                    typeNodes.push(tp.constraint);
                }
                if (tp.default) {
                    typeNodes.push(tp.default);
                }
                tpParts.push(this.copy(tp.getText(), this.startOf(tp)));
            }
            typeParams = `<${tpParts.join(', ')}>`;
        }
        const parameters = sig.parameters;
        const hasLaterRequired = new Array(parameters.length).fill(false);
        let seenRequired = false;
        for (let i = parameters.length - 1; i >= 0; i--) {
            hasLaterRequired[i] = seenRequired;
            const p = parameters[i];
            if (!p.questionToken && !p.initializer && !p.dotDotDotToken) {
                seenRequired = true;
            }
        }
        const params = [];
        const droppedScopeNames = new Set();
        if (this.ts.isFunctionExpression(sig) && sig.name) {
            droppedScopeNames.add(sig.name.text);
        }
        for (let i = 0; i < parameters.length; i++) {
            const param = parameters[i];
            let paramTypeStr;
            if (param.type) {
                typeNodes.push(param.type);
                paramTypeStr = this.copy(param.type.getText(), this.startOf(param.type));
            }
            else if (param.initializer) {
                paramTypeStr = this.synthesizeWidenedLiteralType(param.initializer);
            }
            if (!paramTypeStr) {
                return undefined;
            }
            let paramName;
            if (this.ts.isIdentifier(param.name)) {
                paramName = this.copy(param.name.text, this.startOf(param.name));
            }
            else {
                paramName = `arg${i}`;
                this.collectBindingIdentifiers(param.name, droppedScopeNames);
            }
            const rest = param.dotDotDotToken ? '...' : '';
            const isOptional = !!param.questionToken || (!!param.initializer && !hasLaterRequired[i]);
            const needsUndefined = !!param.initializer && hasLaterRequired[i] && !param.questionToken;
            params.push(`${rest}${paramName}${isOptional ? '?' : ''}: ${needsUndefined ? `(${paramTypeStr}) | undefined` : paramTypeStr}`);
        }
        if (droppedScopeNames.size > 0 &&
            this.referencesAnyTypeQuery(typeNodes, droppedScopeNames)) {
            return undefined;
        }
        const retType = this.copy(sig.type.getText(), this.startOf(sig.type));
        return { typeParams, params, retType, typeNodes, localTypeParams };
    }
    collectBindingIdentifiers(node, out) {
        if (this.ts.isBindingElement(node)) {
            this.collectBindingIdentifiers(node.name, out);
            return;
        }
        if (this.ts.isIdentifier(node)) {
            out.add(node.text);
            return;
        }
        this.ts.forEachChild(node, (child) => this.collectBindingIdentifiers(child, out));
    }
    referencesAnyTypeQuery(nodes, names) {
        let found = false;
        const walk = (node) => {
            if (found)
                return;
            if (this.ts.isTypeQueryNode(node)) {
                let expr = node.exprName;
                while (!this.ts.isIdentifier(expr)) {
                    expr = expr.left;
                }
                if (names.has(expr.text)) {
                    found = true;
                    return;
                }
            }
            this.ts.forEachChild(node, walk);
        };
        for (const node of nodes) {
            walk(node);
            if (found)
                return true;
        }
        return false;
    }
    synthesizeConstLiteralType(expr) {
        if (this.ts.isStringLiteralLike(expr)) {
            return JSON.stringify(expr.text);
        }
        if (this.ts.isNumericLiteral(expr)) {
            return expr.getText();
        }
        if (expr.kind === this.ts.SyntaxKind.BigIntLiteral) {
            return expr.getText();
        }
        if (expr.kind === this.ts.SyntaxKind.TrueKeyword) {
            return 'true';
        }
        if (expr.kind === this.ts.SyntaxKind.FalseKeyword) {
            return 'false';
        }
        if (expr.kind === this.ts.SyntaxKind.PrefixUnaryExpression) {
            const unary = expr;
            if ((unary.operator === this.ts.SyntaxKind.MinusToken ||
                unary.operator === this.ts.SyntaxKind.PlusToken) &&
                (this.ts.isNumericLiteral(unary.operand) ||
                    unary.operand.kind === this.ts.SyntaxKind.BigIntLiteral)) {
                const sign = unary.operator === this.ts.SyntaxKind.MinusToken ? '-' : '';
                return `${sign}${unary.operand.getText()}`;
            }
        }
        return undefined;
    }
    synthesizeWidenedLiteralType(expr) {
        if (this.ts.isStringLiteralLike(expr)) {
            return 'string';
        }
        if (this.ts.isNumericLiteral(expr)) {
            return 'number';
        }
        if (expr.kind === this.ts.SyntaxKind.BigIntLiteral) {
            return 'bigint';
        }
        if (expr.kind === this.ts.SyntaxKind.TrueKeyword ||
            expr.kind === this.ts.SyntaxKind.FalseKeyword) {
            return 'boolean';
        }
        if (expr.kind === this.ts.SyntaxKind.PrefixUnaryExpression) {
            const unary = expr;
            if (unary.operator === this.ts.SyntaxKind.MinusToken ||
                unary.operator === this.ts.SyntaxKind.PlusToken) {
                if (this.ts.isNumericLiteral(unary.operand)) {
                    return 'number';
                }
                if (unary.operand.kind === this.ts.SyntaxKind.BigIntLiteral) {
                    return 'bigint';
                }
            }
        }
        return undefined;
    }
    /**
     * True if uses runes or top level await or await in template expressions
     */
    isRunesMode() {
        return this.hasRunesGlobals || this.hasPropsRune() || this.isRunes;
    }
}

/**
 * Throw an error with start/end pos like the Svelte compiler does
 */
function throwError(start, end, message, code) {
    const error = new Error(message);
    error.start = positionAt(start, code);
    error.end = positionAt(end, code);
    throw error;
}
/**
 * Get the line (1-offset) and character (0-offset) based on the offset
 * @param offset The index of the position
 * @param text The text for which the position should be retrived
 */
function positionAt(offset, text) {
    offset = clamp(offset, 0, text.length);
    const lineOffsets = getLineOffsets(text);
    let low = 0;
    let high = lineOffsets.length;
    if (high === 0) {
        return { line: 1, column: offset };
    }
    while (low < high) {
        const mid = Math.floor((low + high) / 2);
        if (lineOffsets[mid] > offset) {
            high = mid;
        }
        else {
            low = mid + 1;
        }
    }
    // low is the least x for which the line offset is larger than the current offset
    // or array.length if no line offset is larger than the current offset
    return { line: low, column: offset - lineOffsets[low - 1] };
}
function clamp(num, min, max) {
    return Math.max(min, Math.min(max, num));
}
function getLineOffsets(text) {
    const lineOffsets = [];
    let isLineStart = true;
    for (let i = 0; i < text.length; i++) {
        if (isLineStart) {
            lineOffsets.push(i);
            isLineStart = false;
        }
        const ch = text.charAt(i);
        isLineStart = ch === '\r' || ch === '\n';
        if (ch === '\r' && i + 1 < text.length && text.charAt(i + 1) === '\n') {
            i++;
        }
    }
    if (isLineStart && text.length > 0) {
        lineOffsets.push(text.length);
    }
    return lineOffsets;
}

class Generics {
    constructor(ts, str, astOffset, script, spanMapGenerator) {
        var _a, _b, _c, _d, _e;
        this.ts = ts;
        this.str = str;
        this.astOffset = astOffset;
        this.spanMapGenerator = spanMapGenerator;
        /**
         * The whole `T extends boolean`. In declaration mode, they're copies of the original text mapped
         * there (so don't parse them).
         */
        this.definitions = [];
        /**
         * Like `definitions`, without the `const` modifier (`const T extends string` → `T extends string`),
         * which is only allowed on type parameters of functions, methods and classes (TS1277)
         */
        this.typeAliasDefinitions = [];
        this.typeReferences = [];
        /** The `T` in `T extends boolean` */
        this.references = [];
        this.genericsAttr = getGenericsAttr(script);
        const generics = (_b = (_a = this.genericsAttr) === null || _a === void 0 ? void 0 : _a.value[0]) === null || _b === void 0 ? void 0 : _b.raw;
        if (generics) {
            const typeParameters = this.getGenericTypeParameters(generics);
            // Offsets in the parsed `<${generics}>` are one more than in the attribute value
            const valueStart = this.getAttributeValueStart(generics);
            const copy = (text, offset) => valueStart === undefined
                ? text
                : mapCopy(this.spanMapGenerator, text, valueStart + offset - 1);
            this.definitions =
                (_c = typeParameters === null || typeParameters === void 0 ? void 0 : typeParameters.map((param) => copy(param.getText(), param.getStart()))) !== null && _c !== void 0 ? _c : [];
            this.typeAliasDefinitions =
                (_d = typeParameters === null || typeParameters === void 0 ? void 0 : typeParameters.map((param) => copy(param.getText().slice(param.name.getStart() - param.getStart()), param.name.getStart()))) !== null && _d !== void 0 ? _d : [];
            this.references = (_e = typeParameters === null || typeParameters === void 0 ? void 0 : typeParameters.map((param) => param.name.getText())) !== null && _e !== void 0 ? _e : [];
        }
        else {
            this.genericsAttr = undefined;
        }
    }
    /** Original start of the generics attribute's value `raw`, without the quote */
    getAttributeValueStart(raw) {
        let start = this.genericsAttr.value[0].start;
        const original = this.str.original;
        if (original.charAt(start) === '"' || original.charAt(start) === "'") {
            start++;
        }
        return original.startsWith(raw, start) ? start : undefined;
    }
    getGenericTypeParameters(rawGenericsAttr) {
        const sourceFile = parseScriptRequest(this.ts, createGenericsParseRequest(rawGenericsAttr));
        const firstStatement = sourceFile.statements[0];
        if (!firstStatement || !this.ts.isExpressionStatement(firstStatement)) {
            return;
        }
        const arrowFunction = firstStatement.expression;
        if (!this.ts.isArrowFunction(arrowFunction)) {
            return;
        }
        return arrowFunction.typeParameters;
    }
    addIfIsGeneric(node) {
        var _a, _b;
        if (this.ts.isTypeAliasDeclaration(node) && this.is$$GenericType(node.type)) {
            if (this.genericsAttr) {
                throw new Error('Invalid $$Generic declaration: $$Generic definitions are not allowed when the generics attribute is present on the script tag');
            }
            if (((_a = node.type.typeArguments) === null || _a === void 0 ? void 0 : _a.length) > 1) {
                throw new Error('Invalid $$Generic declaration: Only one type argument allowed');
            }
            // the name and the constraint are copies, ` extends ` is not
            const name = mapCopy(this.spanMapGenerator, node.name.text, this.astOffset + node.name.getStart());
            if (((_b = node.type.typeArguments) === null || _b === void 0 ? void 0 : _b.length) === 1) {
                const typeArgument = node.type.typeArguments[0];
                const typeReference = typeArgument.getText();
                const definition = `${name} extends ${mapCopy(this.spanMapGenerator, typeReference, this.astOffset + typeArgument.getStart())}`;
                this.typeReferences.push(typeReference);
                this.definitions.push(definition);
                this.typeAliasDefinitions.push(definition);
            }
            else {
                this.definitions.push(name);
                this.typeAliasDefinitions.push(name);
            }
            this.references.push(node.name.text);
            this.str.remove(this.astOffset + node.getStart(), this.astOffset + node.getEnd());
        }
    }
    throwIfIsGeneric(node) {
        if (this.ts.isTypeAliasDeclaration(node) && this.is$$GenericType(node.type)) {
            throwError(this.astOffset + node.getStart(), this.astOffset + node.getEnd(), '$$Generic declarations are only allowed in the instance script', this.str.original);
        }
    }
    is$$GenericType(node) {
        return (this.ts.isTypeReferenceNode(node) &&
            this.ts.isIdentifier(node.typeName) &&
            node.typeName.text === '$$Generic');
    }
    getTypeReferences() {
        return this.typeReferences;
    }
    getReferences() {
        return this.references;
    }
    toDefinitionString(addIgnore = false) {
        const surround = addIgnore ? surroundWithIgnoreComments : (str) => str;
        return this.definitions.length ? surround(`<${this.definitions.join(',')}>`) : '';
    }
    /** For type aliases: type parameters can't be `const` there */
    toTypeAliasDefinitionString() {
        return this.typeAliasDefinitions.length ? `<${this.typeAliasDefinitions.join(',')}>` : '';
    }
    toReferencesString() {
        return this.references.length ? `<${this.references.join(',')}>` : '';
    }
    toReferencesAnyString() {
        return this.references.length ? `<${this.references.map(() => 'any').join(',')}>` : '';
    }
    has() {
        return this.definitions.length > 0;
    }
}

/**
 * Tracks all store-usages as well as all variable declarations and imports in the component.
 *
 * In the modification-step at the end, all variable declarations and imports which
 * were used as stores are appended with `let $xx = __sveltets_2_store_get(xx)` to create the store variables.
 */
class ImplicitStoreValues {
    constructor(ts, storesResolvedInTemplate = [], renderFunctionStart, isSvelte5Plus, spanMapGenerator) {
        this.ts = ts;
        this.renderFunctionStart = renderFunctionStart;
        this.isSvelte5Plus = isSvelte5Plus;
        this.spanMapGenerator = spanMapGenerator;
        this.accessedStores = new Set();
        this.variableDeclarations = [];
        this.reactiveDeclarations = [];
        this.importStatements = [];
        this.addStoreAccess = this.accessedStores.add.bind(this.accessedStores);
        this.addVariableDeclaration = this.variableDeclarations.push.bind(this.variableDeclarations);
        this.addReactiveDeclaration = this.reactiveDeclarations.push.bind(this.reactiveDeclarations);
        this.addImportStatement = this.importStatements.push.bind(this.importStatements);
        storesResolvedInTemplate.forEach(this.addStoreAccess);
    }
    /**
     * All variable declartaions and imports which
     * were used as stores are appended with `let $xx = __sveltets_2_store_get(xx)` to create the store variables.
     */
    modifyCode(astOffset, str) {
        this.variableDeclarations.forEach((node) => this.attachStoreValueDeclarationToDecl(node, astOffset, str));
        this.reactiveDeclarations.forEach((node) => this.attachStoreValueDeclarationToReactiveAssignment(node, astOffset, str));
        this.attachStoreValueDeclarationOfImportsToRenderFn(str);
    }
    getAccessedStores() {
        return [...this.accessedStores.keys()];
    }
    getGlobals() {
        const globals = new Set(this.accessedStores);
        this.variableDeclarations.forEach((node) => extractIdentifiers(this.ts, node.name).forEach((id) => globals.delete(id.text)));
        this.reactiveDeclarations.forEach((node) => getNamesFromLabeledStatement(this.ts, node).forEach((name) => globals.delete(name)));
        this.importStatements.forEach(({ name }) => name && globals.delete(name.getText()));
        return [...globals].map((name) => `$${name}`);
    }
    attachStoreValueDeclarationToDecl(node, astOffset, str) {
        const storeNames = extractIdentifiers(this.ts, node.name)
            .map((id) => id.text)
            .filter((name) => this.accessedStores.has(name));
        if (!storeNames.length) {
            return;
        }
        const storeDeclarations = surroundWithIgnoreComments(this.createStoreDeclarations(storeNames));
        const nodeEnd = this.ts.isVariableDeclarationList(node.parent) && node.parent.declarations.length > 1
            ? node.parent.declarations[node.parent.declarations.length - 1].getEnd()
            : node.getEnd();
        // Quick-fixing https://github.com/sveltejs/language-tools/issues/1950
        // TODO think about a SourceMap-wrapper that does these things for us,
        // or investigate altering the inner workings of SourceMap, or investigate
        // if we can always use prependStr here (and elsewhere, too)
        if (getCurrentPrepends(str, nodeEnd + astOffset).length) {
            preprendStr(str, nodeEnd + astOffset, storeDeclarations);
        }
        else {
            str.appendRight(nodeEnd + astOffset, storeDeclarations);
        }
    }
    attachStoreValueDeclarationToReactiveAssignment(node, astOffset, str) {
        const storeNames = getNamesFromLabeledStatement(this.ts, node).filter((name) => this.accessedStores.has(name));
        if (!storeNames.length) {
            return;
        }
        const storeDeclarations = surroundWithIgnoreComments(this.createStoreDeclarations(storeNames));
        const endPos = node.getEnd() + astOffset;
        // Quick-fixing https://github.com/sveltejs/language-tools/issues/1097
        // TODO think about a SourceMap-wrapper that does these things for us,
        // or investigate altering the inner workings of SourceMap, or investigate
        // if we can always use prependStr here (and elsewhere, too)
        if (str.original.charAt(endPos - 1) !== ';') {
            preprendStr(str, endPos, storeDeclarations);
        }
        else {
            str.appendRight(endPos, storeDeclarations);
        }
    }
    attachStoreValueDeclarationOfImportsToRenderFn(str) {
        const storeNames = this.importStatements
            .filter((declaration) => declaration.name &&
            (!this.isSvelte5Plus || !this.isSvelteStoreDerivedImport(declaration)) &&
            this.accessedStores.has(declaration.name.getText()))
            .map(({ name }) => name.getText());
        if (!storeNames.length) {
            return;
        }
        const storeDeclarations = surroundWithIgnoreComments(this.createStoreDeclarations(storeNames));
        str.appendRight(this.renderFunctionStart, storeDeclarations);
    }
    isSvelteStoreDerivedImport(declaration) {
        // named import of 'derived' from 'svelte/store'
        if (!this.ts.isImportSpecifier(declaration) || declaration.name.text !== 'derived') {
            return false;
        }
        const importDeclaration = declaration.parent.parent.parent;
        return (this.ts.isImportDeclaration(importDeclaration) &&
            importDeclaration.moduleSpecifier &&
            this.ts.isStringLiteral(importDeclaration.moduleSpecifier) &&
            importDeclaration.moduleSpecifier.text === 'svelte/store');
    }
    createStoreDeclarations(storeNames) {
        let declarations = '';
        for (let i = 0; i < storeNames.length; i++) {
            declarations += this.createStoreDeclaration(storeNames[i]);
        }
        return declarations;
    }
    createStoreDeclaration(storeName) {
        // The language server reports misused stores (errors at the argument) at the $store usages
        const argument = this.spanMapGenerator
            ? this.spanMapGenerator.keepDiagnostics(storeName)
            : storeName;
        return `;let $${storeName} = __sveltets_2_store_get(${argument});`;
    }
}

class ImplicitTopLevelNames {
    constructor(ts, str, astOffset) {
        this.ts = ts;
        this.str = str;
        this.astOffset = astOffset;
        this.map = new Set();
    }
    add(node) {
        this.map.add(node);
    }
    handleReactiveStatement(node, binaryExpression) {
        if (binaryExpression) {
            this.wrapExpressionWithInvalidate(binaryExpression.right);
        }
        else {
            const start = node.getStart() + this.astOffset;
            const end = node.getEnd() + this.astOffset;
            this.str.prependLeft(start, ';() => {');
            preprendStr(this.str, end, '}');
        }
    }
    wrapExpressionWithInvalidate(expression) {
        if (!expression) {
            return;
        }
        const start = expression.getStart() + this.astOffset;
        const end = expression.getEnd() + this.astOffset;
        // $: a = { .. }..  /  $: a = .. as ..  =>   () => ( .. )
        if (this.ts.isObjectLiteralExpression(expression) ||
            (expression.getText().startsWith('{') &&
                this.isNodeStartsWithObjectLiteral(expression)) ||
            this.ts.isAsExpression(expression)) {
            this.str.appendLeft(start, '(');
            this.str.appendRight(end, ')');
        }
        this.str.prependLeft(start, '__sveltets_2_invalidate(() => ');
        preprendStr(this.str, end, ')');
        // Not adding ';' at the end because right now this function is only invoked
        // in situations where there is a line break of ; guaranteed to be present (else the code is invalid)
    }
    isNodeStartsWithObjectLiteral(node) {
        if (this.ts.isObjectLiteralExpression(node)) {
            return true;
        }
        if (this.ts.isElementAccessExpression(node)) {
            return this.isNodeStartsWithObjectLiteral(node.expression);
        }
        if (this.ts.isBinaryExpression(node)) {
            return this.isNodeStartsWithObjectLiteral(node.left);
        }
        if (this.ts.isConditionalExpression(node)) {
            return this.isNodeStartsWithObjectLiteral(node.condition);
        }
        return node
            .getChildren()
            .filter((e) => e.pos === node.pos)
            .some((child) => this.isNodeStartsWithObjectLiteral(child));
    }
    modifyCode(rootVariables) {
        const declared = [];
        for (const node of this.map.values()) {
            const names = getNamesFromLabeledStatement(this.ts, node);
            if (names.length === 0) {
                continue;
            }
            const implicitTopLevelNames = names.filter((name) => !rootVariables.has(name));
            declared.push(...implicitTopLevelNames);
            const pos = node.label.getStart();
            if (this.hasOnlyImplicitTopLevelNames(names, implicitTopLevelNames)) {
                // remove '$:' label
                this.str.remove(pos + this.astOffset, pos + this.astOffset + 2);
                this.str.prependRight(pos + this.astOffset, 'let ');
                this.removeBracesFromParenthizedExpression(node);
            }
            else {
                implicitTopLevelNames.forEach((name) => {
                    this.str.prependRight(pos + this.astOffset, `let ${name};\n`);
                });
            }
        }
        return declared;
    }
    hasOnlyImplicitTopLevelNames(names, implicitTopLevelNames) {
        return names.length === implicitTopLevelNames.length;
    }
    removeBracesFromParenthizedExpression(node) {
        // If expression is of type `$: ({a} = b);`,
        // remove the surrounding braces so that the transformation
        // to `let {a} = b;` produces valid code.
        if (this.ts.isExpressionStatement(node.statement) &&
            isParenthesizedObjectOrArrayLiteralExpression(this.ts, node.statement.expression)) {
            const parenthesizedExpression = node.statement.expression;
            const parenthesisStart = parenthesizedExpression.getStart() + this.astOffset;
            const expressionStart = parenthesizedExpression.expression.getStart() + this.astOffset;
            this.str.overwrite(parenthesisStart, expressionStart, '', { contentOnly: true });
            const parenthesisEnd = parenthesizedExpression.getEnd() + this.astOffset;
            const expressionEnd = parenthesizedExpression.expression.getEnd() + this.astOffset;
            // We need to keep the `)` of the "wrap with invalidate" expression above.
            // We overwrite the same range so it's needed.
            overwriteStr(this.str, expressionEnd, parenthesisEnd, ')', true);
        }
    }
}

/**
 * Transform type assertion to as expression: <Type>a => a as Type
 */
function handleTypeAssertion(str, assertion, astOffset) {
    const { expression, type } = assertion;
    const assertionStart = assertion.getStart() + astOffset;
    const typeStart = type.getStart() + astOffset;
    const typeEnd = type.getEnd() + astOffset;
    const expressionStart = expression.getStart() + astOffset;
    const expressionEnd = expression.getEnd() + astOffset;
    str.appendLeft(expressionEnd, ' as ');
    // move 'HTMLElement' to the end of expression
    str.move(assertionStart, typeEnd, expressionEnd);
    str.remove(assertionStart, typeStart);
    // remove '>'
    str.remove(typeEnd, expressionStart);
}

function moveAllInstanceImports(ts, tsAst, astOffset, hasModuleScript, scriptStart, str, scriptContentEnd, spanMapGenerator) {
    let prepend = hasModuleScript ? '\n\n' : '\n';
    const pending = [];
    let lastMovedEnd;
    const adjustSpanMap = spanMapGenerator && !spanMapGenerator.declarationMode;
    for (const statement of tsAst.statements) {
        if (ts.isImportDeclaration(statement) || ts.isImportEqualsDeclaration(statement)) {
            pending.push(statement);
            continue;
        }
        if (pending.length) {
            lastMovedEnd = moveImportGroup(ts, pending, str, astOffset, scriptStart, prepend, adjustSpanMap ? spanMapGenerator : undefined);
            pending.length = 0;
            prepend = '\n';
        }
    }
    if (pending.length) {
        lastMovedEnd = moveImportGroup(ts, pending, str, astOffset, scriptStart, prepend, adjustSpanMap ? spanMapGenerator : undefined);
        pending.length = 0;
    }
    if (lastMovedEnd != undefined) {
        const charBefore = str.original.charCodeAt(lastMovedEnd - 1);
        if (charBefore !== 10 /*\n*/) {
            str.appendLeft(lastMovedEnd, '\n');
        }
        if (adjustSpanMap) {
            anchorPostImportPosition(str, lastMovedEnd, scriptContentEnd, spanMapGenerator);
        }
    }
}
/**
 * TS7 rejects JSDoc imports inside $$render, and drops them during declaration emit.
 * (TS6 treats them as if they were at the top level of the file.)
 */
function moveJsDocImports(ts, tsAst, astOffset, scriptStart, str, spanMapGenerator) {
    let hasImports = false;
    const moved = [];
    // getJSDocTags only sees the last block. Move just the import tags so that
    // other tags (e.g. @type) stay attached to the original declaration.
    const move = (root) => {
        var _a;
        // `/** .. */ (a).b()`: the comment belongs to the parenthesized expression, not the statement
        let node = root;
        while (!node.jsDoc) {
            node = ts.forEachChild(node, (child) => child);
            if ((node === null || node === void 0 ? void 0 : node.pos) !== root.pos)
                return;
        }
        for (const doc of node.jsDoc) {
            for (const tag of (_a = doc.tags) !== null && _a !== void 0 ? _a : []) {
                if (tag.kind === ts.SyntaxKind.JSDocImportTag) {
                    const start = astOffset + tag.pos;
                    const end = astOffset + tag.end;
                    moved.push([start, end]);
                    const directive = doc.tags.length === 1
                        ? precedingDirective(str.original, astOffset, start)
                        : undefined;
                    if (directive !== undefined) {
                        // Keep the script-start insertion point for snippets and store declarations.
                        const from = Math.max(directive, astOffset + 1);
                        if (from !== directive) {
                            str.overwrite(directive, from, ' ', { contentOnly: true });
                        }
                        str.appendRight(from, '\n' + str.original.slice(directive, from));
                        str.appendLeft(astOffset + doc.end, '\n');
                        str.move(from, astOffset + doc.end, scriptStart + 1);
                    }
                    else {
                        str.appendRight(start, '\n/** ');
                        str.appendLeft(end, ' */\n');
                        str.move(start, end, scriptStart + 1);
                    }
                }
            }
        }
    };
    for (const node of [...tsAst.statements, tsAst.endOfFileToken]) {
        // Leading comments on regular imports already moved with them.
        if (ts.isImportDeclaration(node) || ts.isImportEqualsDeclaration(node)) {
            hasImports = true;
            continue;
        }
        move(node);
        // `let a, /** @import .. */ b`: the comment belongs to the declaration of `b`
        if (ts.isVariableStatement(node)) {
            node.declarationList.declarations.forEach(move);
        }
    }
    // Without regular imports, TS7 maps the position of new auto-imports to the next verbatim segment.
    // That would be inside the user's comment, so put the first character of the script before it.
    if (moved.length && !hasImports && spanMapGenerator && !spanMapGenerator.declarationMode) {
        const first = String.fromCodePoint(str.original.codePointAt(astOffset));
        str.appendLeft(scriptStart + 1, `/*${spanMapGenerator.mapVerbatim(first, astOffset)}*/`);
    }
    return moved;
}
/** A suppression on the line directly above a standalone JSDoc import. */
function precedingDirective(source, astOffset, start) {
    const newline = source.lastIndexOf('\n', start - 1);
    if (newline < astOffset || source.slice(newline + 1, start).trim() !== '/**')
        return;
    const prev = Math.max(astOffset, source.lastIndexOf('\n', newline - 1) + 1);
    const line = source.slice(prev, newline).trim();
    if (/^\/\/\/?\s*@ts-(?:expect-error|ignore)\b/.test(line) ||
        (/^\/\*+\s*@ts-(?:expect-error|ignore)\b/.test(line) &&
            line.indexOf('*/') === line.length - 2)) {
        return prev;
    }
}
function moveImportGroup(ts, imports, str, astOffset, scriptStart, prependStr, spanMapGenerator) {
    // Starting from the start line of the import or its leading comment
    // Avoid moving the astOffset so that the $store declaration and snippet won't move with it.
    const start = nextLineOrNonWhitespace(ts, str.original, imports[0].pos + astOffset);
    if (prependStr) {
        str.appendRight(start, prependStr);
    }
    // TS7 rejects auto-imports inserted at `start` if another segment in `$$render()` ends at
    // `start` in original coordinates (e.g. the `\n` right after `<script>` or a preceding
    // statement's trailing `\n`). Drop that single separator character's mapping so `start` is
    // unambiguous.
    if (spanMapGenerator && start > astOffset && /[\r\n \t;]/.test(str.original[start - 1])) {
        spanMapGenerator.ignoreMappingForPosition(start - 1);
    }
    // Next auto-import is inserted here. Remove import also ends with here.
    const end = nextLineOrNonWhitespace(ts, str.original, imports[imports.length - 1].end + astOffset);
    str.move(start, end, scriptStart + 1);
    return end;
}
/**
 * TS7 inserts new auto-imports that sort after the last existing import at the start of the line
 * immediately following `lastMovedEnd` (right before `function $$render()`). In TS7's span map,
 * the exclusive end of a non-last `Verbatim` segment does not map cleanly unless a `Verbatim`
 * segment starts there. Emit a `SpanMapFeature.None` verbatim whitespace anchor at `lastMovedEnd`
 * so TS7 can map the insertion edit back into `<script>` without affecting any cursor features.
 */
function anchorPostImportPosition(str, lastMovedEnd, scriptContentEnd, spanMapGenerator) {
    const original = str.original;
    const endedWithNewline = original.charCodeAt(lastMovedEnd - 1) === 10; /*\n*/
    // Best case: the next line in `<script>` starts with whitespace (indentation or a blank line).
    // Moving that single whitespace unit to the post-import line keeps the virtual and original
    // spans contiguous and makes TS7 insert directly at column 0 of the next line.
    if (endedWithNewline &&
        scriptContentEnd !== undefined &&
        lastMovedEnd < scriptContentEnd &&
        /[ \t\r\n]/.test(original[lastMovedEnd])) {
        const len = original.charCodeAt(lastMovedEnd) === 13 /*\r*/ &&
            original.charCodeAt(lastMovedEnd + 1) === 10 /*\n*/
            ? 2
            : 1;
        for (let i = 0; i < len; i++) {
            spanMapGenerator.ignoreMappingForPosition(lastMovedEnd + i);
        }
        const ws = original.slice(lastMovedEnd, lastMovedEnd + len);
        str.appendLeft(lastMovedEnd, spanMapGenerator.mapVerbatim(ws, lastMovedEnd, SpanMapFeature.None));
        return;
    }
    // Fallback when the line after the last import has no leading whitespace (unindented code or
    // `</script>`): leave the import's trailing line break unmapped and emit a verbatim copy of it
    // on the next virtual line. TS7 inserts right before that line break in the original file.
    if (endedWithNewline) {
        const nlLen = original.charCodeAt(lastMovedEnd - 2) === 13 /*\r*/ ? 2 : 1;
        const nlOrig = lastMovedEnd - nlLen;
        for (let i = 0; i < nlLen; i++) {
            spanMapGenerator.ignoreMappingForPosition(nlOrig + i);
        }
        const nl = original.slice(nlOrig, lastMovedEnd);
        str.appendLeft(lastMovedEnd, spanMapGenerator.mapVerbatim(nl, nlOrig, SpanMapFeature.None));
    }
}

function flatten(arr) {
    return arr.reduce((acc, val) => acc.concat(val), []);
}

class InterfacesAndTypes {
    constructor() {
        this.node = null;
        this.all = [];
        this.references = new Map();
    }
    add(node) {
        this.all.push(node);
    }
    getNodesWithNames(names) {
        return this.all.filter((node) => names.includes(node.name.text));
    }
    // The following could be used to create a informative error message in case
    // someone has an interface that both references a generic and is used by one:
    addReference(reference) {
        if (!this.node) {
            return;
        }
        const references = this.references.get(this.node) || [];
        references.push(reference);
        this.references.set(this.node, references);
    }
    getNodesThatReferenceType(name) {
        const nodes = [];
        for (const [node, references] of this.references) {
            if (references.some((r) => r.typeName.getText() === name)) {
                nodes.push(node);
            }
        }
        return nodes;
    }
    getNodesThatRecursivelyReferenceType(name) {
        let types = [name];
        const nodes = new Set();
        while (types.length !== 0) {
            const newTypes = flatten(types.map((type) => this.getNodesThatReferenceType(type))).filter((t) => !nodes.has(t));
            newTypes.forEach((t) => nodes.add(t));
            types = newTypes.map((t) => t.name.text);
        }
        return [...nodes.values()];
    }
    getNodesThatRecursivelyReferenceTypes(names) {
        return flatten(names.map((name) => this.getNodesThatRecursivelyReferenceType(name)));
    }
}

/**
 * Content mapper mode only (TypeScript 7 reports the diagnostics of the output as they are; the TS6
 * language server filters them afterwards in `DiagnosticsProvider`, so its output stays as it is):
 *
 * - "Unused label." (7028) on the `$` of a top-level `$:` statement: an `Ignore` directive over the
 *   label. Nothing else starts a diagnostic there.
 * - "Left side of comma operator is unused and has no side effects." (2695) in `$: a, b, update()`:
 *   listing `let`s as dependencies is intended. Like TS6, the error is kept for the other operands,
 *   on the operand itself. Each operand but the last is rewritten so that TypeScript decides this:
 *   a `let` becomes `__sveltets_2_any(a)` (a call has side effects), any other operand without
 *   side effects becomes `(b, __sveltets_2_any(0))` (TypeScript reports the error on `b`, and the
 *   comma expressions around it don't get one of their own). That's done for the expression of the
 *   `$:` statement, and for the expression statements directly in a `$: { ... }` block.
 */
function handleReactiveStatementDiagnostics(ts, str, astOffset, tsAst, reactiveStatements, spanMapGenerator) {
    if (!spanMapGenerator || !reactiveStatements.length) {
        return;
    }
    const lets = getTopLevelLets(ts, tsAst, reactiveStatements);
    for (const statement of reactiveStatements) {
        const label = statement.label;
        spanMapGenerator.ignoreDiagnosticsOf(str, astOffset + label.getStart(), astOffset + label.getEnd());
        const expressions = [];
        if (ts.isExpressionStatement(statement.statement)) {
            expressions.push(statement.statement.expression);
        }
        else if (ts.isBlock(statement.statement)) {
            for (const inner of statement.statement.statements) {
                if (ts.isExpressionStatement(inner)) {
                    expressions.push(inner.expression);
                }
            }
        }
        // Known limit: `lets` are the top-level ones by name, block-local bindings in `$: { ... }`
        // aren't taken into account
        for (const expression of expressions) {
            for (const operand of getCommaOperands(ts, expression).slice(0, -1)) {
                const start = astOffset + operand.getStart();
                const end = astOffset + operand.getEnd();
                if (ts.isIdentifier(operand) && (lets.has(operand.text) || isStore(operand))) {
                    str.prependRight(start, '__sveltets_2_any(');
                    str.appendLeft(end, ')');
                }
                else if (!hasSideEffects(ts, operand)) {
                    str.prependRight(start, '(');
                    str.appendLeft(end, ', __sveltets_2_any(0))');
                }
            }
        }
    }
}
/** `a, b, c` → `[a, b, c]` (commas are left-associative). Not a comma expression → `[expression]` */
function getCommaOperands(ts, expression) {
    const operands = [];
    let current = expression;
    while (isComma(ts, current)) {
        operands.unshift(current.right);
        current = current.left;
    }
    operands.unshift(current);
    return operands;
}
function isComma(ts, node) {
    return ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.CommaToken;
}
const ASSIGNMENT_OPERATORS = [
    'EqualsToken',
    'PlusEqualsToken',
    'MinusEqualsToken',
    'AsteriskAsteriskEqualsToken',
    'AsteriskEqualsToken',
    'SlashEqualsToken',
    'PercentEqualsToken',
    'AmpersandEqualsToken',
    'BarEqualsToken',
    'CaretEqualsToken',
    'LessThanLessThanEqualsToken',
    'GreaterThanGreaterThanGreaterThanEqualsToken',
    'GreaterThanGreaterThanEqualsToken',
    'BarBarEqualsToken',
    'AmpersandAmpersandEqualsToken',
    'QuestionQuestionEqualsToken'
];
/**
 * Calls, `new`, tagged templates, assignments, `++`/`--`, `await`, `delete` (`yield` can't appear
 * here). Only by kind: the facade has no guards for most of these, and the kinds are read by name.
 */
function hasSideEffects(ts, node) {
    const SK = ts.SyntaxKind;
    const effectKinds = new Set([
        SK.CallExpression,
        SK.NewExpression,
        SK.TaggedTemplateExpression,
        SK.AwaitExpression,
        SK.DeleteExpression
    ]);
    const assignments = new Set(ASSIGNMENT_OPERATORS.map((name) => SK[name]));
    const increments = new Set([SK.PlusPlusToken, SK.MinusMinusToken]);
    let found = false;
    const visit = (child) => {
        if (found) {
            return;
        }
        if (effectKinds.has(child.kind) ||
            (ts.isBinaryExpression(child) && assignments.has(child.operatorToken.kind)) ||
            ((child.kind === SK.PrefixUnaryExpression ||
                child.kind === SK.PostfixUnaryExpression) &&
                increments.has(child.operator))) {
            found = true;
            return;
        }
        if (ts.isFunctionLike(child) || child.kind === SK.ClassExpression) {
            // not evaluated here
            return;
        }
        ts.forEachChild(child, visit);
    };
    visit(node);
    return found;
}
/** `$store`: a store value, declared with `let` by svelte2tsx */
function isStore(identifier) {
    return identifier.text.startsWith('$') && identifier.text !== '$';
}
/**
 * Top-level `let`s (TS6: `getDefinitionAtPosition(...).kind === 'let'`): declared with `let` or
 * `export let`, and the names `$: name = ...` declares implicitly
 */
function getTopLevelLets(ts, tsAst, reactiveStatements) {
    const lets = new Set();
    for (const statement of tsAst.statements) {
        if (ts.isVariableStatement(statement) &&
            statement.declarationList.flags & ts.NodeFlags.Let) {
            for (const declaration of statement.declarationList.declarations) {
                for (const identifier of extractIdentifiers(ts, declaration.name)) {
                    lets.add(identifier.text);
                }
            }
        }
    }
    for (const statement of reactiveStatements) {
        if (ts.isExpressionStatement(statement.statement) &&
            ts.isBinaryExpression(statement.statement.expression) &&
            statement.statement.expression.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
            for (const identifier of extractIdentifiers(ts, statement.statement.expression.left)) {
                lets.add(identifier.text);
            }
        }
    }
    return lets;
}

function processInstanceScriptContent(ts, str, script, events, implicitStoreValues, mode, moduleAst, isTSFile, basename, isSvelte5Plus, isRunes, emitJsDoc, rewriteExternalImports, spanMapGenerator = undefined) {
    const htmlx = str.original;
    const tsAst = parseScriptRequest(ts, createScriptParseRequest(ts, htmlx, script, false));
    const astOffset = script.content.start;
    const exportedNames = new ExportedNames(ts, str, astOffset, basename, isTSFile, isSvelte5Plus, isRunes, emitJsDoc, spanMapGenerator);
    const generics = new Generics(ts, str, astOffset, script, spanMapGenerator);
    const interfacesAndTypes = new InterfacesAndTypes();
    if (moduleAst) {
        moduleAst.tsAst.forEachChild((n) => exportedNames.hoistableInterfaces.analyzeModuleScriptNode(n));
    }
    const implicitTopLevelNames = new ImplicitTopLevelNames(ts, str, astOffset);
    /** Top-level `$:` statements */
    const reactiveStatements = [];
    let uses$$props = false;
    let uses$$restProps = false;
    let uses$$slots = false;
    let uses$$SlotsInterface = false;
    let hasTopLevelAwait = false;
    //track if we are in a declaration scope
    let isDeclaration = false;
    //track the variable declaration node
    let variableDeclarationNode = null;
    //track $store variables since we are only supposed to give top level scopes special treatment, and users can declare $blah variables at higher scopes
    //which prevents us just changing all instances of Identity that start with $
    let pendingStoreResolutions = [];
    let scope = new Scope$1();
    const rootScope = scope;
    //track is the variable declared as `props` comes from `$props()`
    let isPropsDeclarationRune = false;
    const pushScope = () => (scope = new Scope$1(scope));
    const popScope = () => (scope = scope.parent);
    const resolveStore = (pending) => {
        let { node, scope } = pending;
        const name = node.text;
        while (scope) {
            if (scope.declared.has(name)) {
                //we were manually declared, this isn't a store access.
                return;
            }
            scope = scope.parent;
        }
        const storename = node.getText().slice(1);
        implicitStoreValues.addStoreAccess(storename);
    };
    const handleIdentifier = (ident, parent) => {
        spanMapGenerator === null || spanMapGenerator === void 0 ? void 0 : spanMapGenerator.addSourceSpan(astOffset + ident.getStart(tsAst), astOffset + ident.end);
        const text = ident.text;
        if (text === '$$props') {
            uses$$props = true;
            return;
        }
        if (text === '$$restProps') {
            uses$$restProps = true;
            return;
        }
        if (text === '$$slots') {
            uses$$slots = true;
            return;
        }
        if (ts.isLabeledStatement(parent) && parent.label == ident) {
            return;
        }
        //if we are in a variable declaration and the identifier is `props` we check the initializer
        if (text === 'props' &&
            variableDeclarationNode &&
            variableDeclarationNode.initializer &&
            ts.isCallExpression(variableDeclarationNode.initializer) &&
            variableDeclarationNode.initializer.getText(tsAst) === '$props()') {
            isPropsDeclarationRune = true;
        }
        if (isDeclaration || ts.isParameter(parent)) {
            if (isNotPropertyNameOfImport(ts, ident) &&
                (!ts.isBindingElement(ident.parent) || ident.parent.name == ident)) {
                // we are a key, not a name, so don't care
                if (text.startsWith('$') || scope == rootScope) {
                    // track all top level declared identifiers and all $ prefixed identifiers
                    scope.declared.add(text);
                }
            }
        }
        else {
            //track potential store usage to be resolved
            if (text.startsWith('$')) {
                if ((!ts.isPropertyAccessExpression(parent) || parent.expression == ident) &&
                    (!ts.isPropertyAssignment(parent) || parent.initializer == ident) &&
                    !ts.isPropertySignature(parent) &&
                    !ts.isPropertyDeclaration(parent) &&
                    !ts.isTypeReferenceNode(parent) &&
                    !ts.isTypeAliasDeclaration(parent) &&
                    !ts.isInterfaceDeclaration(parent)) {
                    let isPropsId = false;
                    if (text === '$props' &&
                        ts.isPropertyAccessExpression(parent) &&
                        parent.parent &&
                        ts.isCallExpression(parent.parent) &&
                        parent.parent.arguments.length === 0) {
                        isPropsId = parent.getText(tsAst) === '$props.id';
                    }
                    // Handle the const { ...props } = $props() case
                    const is_rune = (text === '$props' || text === '$derived' || text === '$state') &&
                        ts.isCallExpression(parent) &&
                        ts.isVariableDeclaration(parent.parent) &&
                        parent.parent.name.getText(tsAst).includes(text.slice(1));
                    if (!is_rune) {
                        pendingStoreResolutions.push({ node: ident, parent, scope, isPropsId });
                    }
                }
            }
        }
    };
    moveAllInstanceImports(ts, tsAst, astOffset, !!moduleAst, script.start, str, script.content.end, spanMapGenerator);
    if (!isTSFile) {
        exportedNames.hoistedJsDocImports = moveJsDocImports(ts, tsAst, astOffset, script.start, str, spanMapGenerator);
    }
    const SK = ts.SyntaxKind;
    // Reuse one callback for every recursive `forEachChild` call; safe because traversal is
    // synchronous and each `walk` frame saves and restores `currentParent` around its children.
    let currentParent = tsAst;
    const walkChild = (child) => walk(child, currentParent);
    const walk = (node, parent) => {
        var _a, _b, _c;
        if (rewriteExternalImports) {
            rewriteExternalImportsInNode(ts, node, rewriteExternalImports, (specifier, rewrite) => {
                str.overwrite(specifier.getStart(tsAst) + astOffset + 1, specifier.getEnd() + astOffset - 1, rewrite.rewritten);
            });
        }
        if (parent === tsAst) {
            exportedNames.hoistableInterfaces.analyzeInstanceScriptNode(node);
        }
        let pushedScope = false;
        let resetDeclaration = false;
        let resetVarDecl = false;
        let resetInterface = false;
        if (ts.isBlock(node) || ts.isFunctionLike(node)) {
            pushScope();
            pushedScope = true;
        }
        if (ts.isVariableDeclaration(parent) && parent.name == node) {
            isDeclaration = true;
            variableDeclarationNode = parent;
            resetDeclaration = true;
            resetVarDecl = true;
        }
        if (ts.isBindingElement(parent) && parent.name == node) {
            isDeclaration = true;
            resetDeclaration = true;
        }
        switch (node.kind) {
            case SK.Identifier:
                handleIdentifier(node, parent);
                break;
            case SK.VariableStatement:
                exportedNames.handleVariableStatement(node, parent);
                break;
            case SK.FunctionDeclaration:
                exportedNames.handleFunctionDeclaration(node, parent);
                break;
            case SK.ClassDeclaration:
                exportedNames.handleExportFunctionOrClass(node);
                break;
            case SK.ExportDeclaration:
                exportedNames.handleExportDeclaration(node);
                break;
            case SK.ImportDeclaration:
                // Check if import is the event dispatcher
                events.checkIfImportIsEventDispatcher(node);
                break;
            case SK.VariableDeclaration: {
                const decl = node;
                events.checkIfIsStringLiteralDeclaration(decl);
                events.checkIfDeclarationInstantiatedEventDispatcher(decl, astOffset, spanMapGenerator);
                // Only top level declarations can be stores
                if (((_b = (_a = decl.parent) === null || _a === void 0 ? void 0 : _a.parent) === null || _b === void 0 ? void 0 : _b.parent) === tsAst) {
                    implicitStoreValues.addVariableDeclaration(decl);
                }
                break;
            }
            case SK.CallExpression:
                events.checkIfCallExpressionIsDispatch(node);
                break;
            case SK.ImportClause:
                isDeclaration = true;
                resetDeclaration = true;
                implicitStoreValues.addImportStatement(node);
                break;
            case SK.ImportSpecifier:
                implicitStoreValues.addImportStatement(node);
                break;
            case SK.TypeAliasDeclaration:
            case SK.InterfaceDeclaration: {
                if (mode === 'dts' && !isTSFile && emitJsDoc)
                    break;
                const decl = node;
                generics.addIfIsGeneric(decl);
                if (is$$EventsDeclaration(ts, decl)) {
                    events.setComponentEventsInterface(decl, astOffset);
                }
                if (is$$SlotsDeclaration(ts, decl)) {
                    uses$$SlotsInterface = true;
                }
                if (is$$PropsDeclaration(ts, decl)) {
                    exportedNames.uses$$Props = true;
                    exportedNames.$$propsNameRange = [
                        decl.name.getStart(tsAst) + astOffset,
                        decl.name.getEnd() + astOffset
                    ];
                }
                interfacesAndTypes.node = decl;
                interfacesAndTypes.add(decl);
                resetInterface = true;
                break;
            }
            case SK.LabeledStatement: {
                //track implicit declarations in reactive blocks at the top level
                const labeled = node;
                if (parent == tsAst && labeled.label.text == '$' && labeled.statement) {
                    reactiveStatements.push(labeled);
                    const binaryExpression = getBinaryAssignmentExpr(ts, labeled);
                    if (binaryExpression) {
                        implicitTopLevelNames.add(labeled);
                        implicitStoreValues.addReactiveDeclaration(labeled);
                    }
                    implicitTopLevelNames.handleReactiveStatement(labeled, binaryExpression);
                }
                break;
            }
            case SK.AwaitExpression:
                // Check for top-level await expressions
                if (isSvelte5Plus && scope === rootScope) {
                    hasTopLevelAwait = true;
                }
                break;
            default:
                // Defensively call function (checking for undefined) because it got added only recently (TS 4.0)
                // and therefore might break people using older TS versions
                // Don't transform in ts mode because <type>value type assertions are valid in this case
                if (mode !== 'ts' && ((_c = ts.isTypeAssertionExpression) === null || _c === void 0 ? void 0 : _c.call(ts, node))) {
                    handleTypeAssertion(str, node, astOffset);
                }
                break;
        }
        const prevParent = currentParent;
        currentParent = node;
        node.forEachChild(walkChild);
        currentParent = prevParent;
        if (pushedScope)
            popScope();
        if (resetDeclaration)
            isDeclaration = false;
        if (resetVarDecl)
            variableDeclarationNode = null;
        if (resetInterface)
            interfacesAndTypes.node = null;
    };
    //walk the ast and convert to tsx as we go
    tsAst.forEachChild(walkChild);
    //resolve stores
    if (isPropsDeclarationRune) {
        //we filter out every pendingStore resolution that `isPropsId` if the variable names `props` comes from `$props()`
        pendingStoreResolutions = pendingStoreResolutions.filter(({ isPropsId }) => !isPropsId);
    }
    pendingStoreResolutions.map(resolveStore);
    handleReactiveStatementDiagnostics(ts, str, astOffset, tsAst, reactiveStatements, spanMapGenerator);
    // declare implicit reactive variables we found in the script
    const implicitReactiveNames = implicitTopLevelNames.modifyCode(rootScope.declared);
    implicitStoreValues.modifyCode(astOffset, str);
    // move interfaces and types out of the render function if they are referenced
    // by a $$Generic, otherwise it will be used before being defined after the transformation
    const nodesToMove = interfacesAndTypes.getNodesWithNames(generics.getTypeReferences());
    for (const node of nodesToMove) {
        moveNode(ts, node, str, astOffset, script.start, tsAst);
    }
    exportedNames.hoistableInterfaces.addDisallowed(implicitStoreValues.getAccessedStores());
    if (spanMapGenerator) {
        exportedNames.hoistableInterfaces.addDisallowed(implicitReactiveNames);
        const genericRefs = generics.getReferences();
        exportedNames.registerPublicTypes(genericRefs);
        events.registerPublicTypes(exportedNames.hoistableInterfaces, genericRefs);
    }
    const alreadyMovedNames = new Set(nodesToMove.map((n) => n.name.text));
    const { hoistable, hoistedPropsUsesGenerics } = exportedNames.hoistableInterfaces.computeHoistable(generics.getReferences(), alreadyMovedNames);
    if (spanMapGenerator) {
        exportedNames.finalizeInlinePropsType(generics, hoistedPropsUsesGenerics);
    }
    const hoisted = exportedNames.hoistableInterfaces.moveComputedHoistable(hoistable, str, astOffset, script.start + 1, // +1 because imports are also moved at that position, and we want to move interfaces after imports
    new Set(nodesToMove));
    if (spanMapGenerator) {
        exportedNames.finalizeUntypedPropsType(script.start + 1);
    }
    if (mode === 'dts' && (isTSFile || !emitJsDoc)) {
        // Transform interface declarations to type declarations because indirectly
        // using interfaces inside the return type of a function is forbidden.
        // This is not a problem for intellisense/type inference but it will
        // break dts generation (file will not be generated).
        if (hoisted) {
            transformInterfacesToTypes(ts, tsAst, str, astOffset, [...hoisted.values()].concat(nodesToMove));
        }
        else {
            transformInterfacesToTypes(ts, tsAst, str, astOffset, nodesToMove);
        }
    }
    return {
        exportedNames,
        events,
        uses$$props,
        uses$$restProps,
        uses$$slots,
        uses$$SlotsInterface,
        generics,
        hasTopLevelAwait
    };
}
function transformInterfacesToTypes(ts, tsAst, str, astOffset, movedNodes) {
    tsAst.statements
        .filter(ts.isInterfaceDeclaration)
        .filter((i) => !movedNodes.includes(i))
        .forEach((node) => {
        var _a;
        str.overwrite(node.getStart() + astOffset, node.getStart() + astOffset + 'interface'.length, 'type');
        if ((_a = node.heritageClauses) === null || _a === void 0 ? void 0 : _a.length) {
            const extendsStart = node.heritageClauses[0].getStart() + astOffset;
            str.overwrite(extendsStart, extendsStart + 'extends'.length, '=');
            const extendsList = node.heritageClauses[0].types;
            let prev = extendsList[0];
            extendsList.slice(1).forEach((heritageClause) => {
                str.overwrite(prev.getEnd() + astOffset, heritageClause.getStart() + astOffset, ' & ');
                prev = heritageClause;
            });
            str.appendLeft(node.heritageClauses[0].getEnd() + astOffset, ' & ');
        }
        else {
            str.prependLeft(str.original.indexOf('{', node.getStart() + astOffset), '=');
        }
    });
}

function createModuleAst(ts, str, script) {
    const htmlx = str.original;
    const tsAst = parseScriptRequest(ts, createScriptParseRequest(ts, htmlx, script, true));
    const astOffset = script.content.start;
    return { htmlx, tsAst, astOffset };
}
function processModuleScriptTag(ts, str, script, implicitStoreValues, moduleAst, rewriteExternalImports) {
    const { htmlx, tsAst, astOffset } = moduleAst;
    const generics = new Generics(ts, str, astOffset, script);
    if (generics.genericsAttr) {
        const start = htmlx.indexOf('generics', script.start);
        throwError(start, start + 8, 'The generics attribute is only allowed on the instance script', str.original);
    }
    const walk = (node) => {
        if (rewriteExternalImports) {
            rewriteExternalImportsInNode(ts, node, rewriteExternalImports, (specifier, rewrite) => {
                str.overwrite(specifier.getStart(tsAst) + astOffset + 1, specifier.getEnd() + astOffset - 1, rewrite.rewritten);
            });
        }
        resolveImplicitStoreValue(ts, node, implicitStoreValues, str, astOffset);
        generics.throwIfIsGeneric(node);
        throwIfIs$$EventsDeclaration(ts, node, str, astOffset);
        throwIfIs$$SlotsDeclaration(ts, node, str, astOffset);
        throwIfIs$$PropsDeclaration(ts, node, str, astOffset);
        ts.forEachChild(node, (n) => walk(n));
    };
    //walk the ast and convert to tsx as we go
    tsAst.forEachChild((n) => walk(n));
    // declare store declarations we found in the script
    implicitStoreValues.modifyCode(astOffset, str);
    const scriptStartTagEnd = htmlx.indexOf('>', script.start) + 1;
    const scriptEndTagStart = htmlx.lastIndexOf('<', script.end - 1);
    str.overwrite(script.start, scriptStartTagEnd, ';', {
        contentOnly: true
    });
    str.overwrite(scriptEndTagStart, script.end, ';', {
        contentOnly: true
    });
}
function resolveImplicitStoreValue(ts, node, implicitStoreValues, str, astOffset) {
    var _a;
    if (ts.isVariableDeclaration(node)) {
        implicitStoreValues.addVariableDeclaration(node);
    }
    if (ts.isImportClause(node)) {
        implicitStoreValues.addImportStatement(node);
    }
    if (ts.isImportSpecifier(node)) {
        implicitStoreValues.addImportStatement(node);
    }
    if ((_a = ts.isTypeAssertionExpression) === null || _a === void 0 ? void 0 : _a.call(ts, node)) {
        handleTypeAssertion(str, node, astOffset);
    }
}
function throwIfIs$$EventsDeclaration(ts, node, str, astOffset) {
    if (is$$EventsDeclaration(ts, node)) {
        throw$$Error(node, str, astOffset, '$$Events');
    }
}
function throwIfIs$$SlotsDeclaration(ts, node, str, astOffset) {
    if (is$$SlotsDeclaration(ts, node)) {
        throw$$Error(node, str, astOffset, '$$Slots');
    }
}
function throwIfIs$$PropsDeclaration(ts, node, str, astOffset) {
    if (is$$PropsDeclaration(ts, node)) {
        throw$$Error(node, str, astOffset, '$$Props');
    }
}
function throw$$Error(node, str, astOffset, type) {
    throwError(node.getStart() + astOffset, node.getEnd() + astOffset, `${type} can only be declared in the instance script`, str.original);
}

function extractTsCheckComment(ts, scriptTagContent) {
    const topOfFileDirectives = [];
    ts.forEachLeadingCommentRange(scriptTagContent, 0, (pos, end, kind) => {
        if (kind !== ts.SyntaxKind.SingleLineCommentTrivia) {
            return;
        }
        let start = pos + 2;
        let charCode = scriptTagContent.charCodeAt(start);
        while (ts.isWhiteSpaceLike(charCode)) {
            start++;
            charCode = scriptTagContent.charCodeAt(start);
        }
        if (charCode !== 64 /* '@' */) {
            return;
        }
        const directiveName = extractDirectiveName(scriptTagContent, start + 1, end);
        if (directiveName === 'ts-check' || directiveName === 'ts-nocheck') {
            topOfFileDirectives.push('// @' + directiveName);
        }
    });
    return topOfFileDirectives;
}
function extractDirectiveName(scriptTagContent, start, end) {
    let pos = start;
    while (pos < end) {
        const charCode = scriptTagContent.charCodeAt(pos);
        if ((charCode > 96 /* 'a' */ && charCode < 123) /* 'z' */ || charCode === 45 /* '-' */) {
            pos++;
            continue;
        }
        break;
    }
    return scriptTagContent.slice(start, pos);
}

function processSvelteTemplate(ts, str, parse, options) {
    var _a;
    const { htmlxAst, tags } = parseHtmlx(str.original, parse, options);
    const topLevelScripts = getTopLevelScriptTags(htmlxAst, tags);
    const isTsFile = options.isTsFile === 'infer'
        ? topLevelScripts.length === 0
            ? Boolean(options.isolatedDeclarations)
            : topLevelScripts.some((tag) => {
                var _a;
                return (_a = tag.attributes) === null || _a === void 0 ? void 0 : _a.some((attribute) => {
                    var _a, _b, _c, _d;
                    return attribute.name === 'lang' &&
                        (((_b = (_a = attribute.value) === null || _a === void 0 ? void 0 : _a[0]) === null || _b === void 0 ? void 0 : _b.raw) === 'ts' ||
                            ((_d = (_c = attribute.value) === null || _c === void 0 ? void 0 : _c[0]) === null || _d === void 0 ? void 0 : _d.raw) === 'typescript');
                });
            })
        : ((_a = options.isTsFile) !== null && _a !== void 0 ? _a : false);
    return {
        ...convertHtmlxToJsx(ts, str, htmlxAst, tags, { ...options, isTsFile }),
        isTsFile
    };
}
function collectScriptParseRequests(ts, htmlx, moduleScriptTag, scriptTag) {
    const requests = [];
    const addTag = (tag, isModule) => {
        var _a, _b, _c;
        requests.push(createScriptParseRequest(ts, htmlx, tag, isModule));
        const generics = (_c = (_b = (_a = getGenericsAttr(tag)) === null || _a === void 0 ? void 0 : _a.value) === null || _b === void 0 ? void 0 : _b[0]) === null || _c === void 0 ? void 0 : _c.raw;
        if (generics) {
            requests.push(createGenericsParseRequest(generics));
        }
    };
    if (moduleScriptTag) {
        addTag(moduleScriptTag, true);
    }
    if (scriptTag) {
        addTag(scriptTag, false);
    }
    return requests;
}
function svelte2tsx(svelte, options) {
    const steps = svelte2tsxSteps(svelte, options);
    let step = steps.next();
    while (!step.done) {
        step = steps.next();
    }
    return step.value;
}
/**
 * Generator version of `svelte2tsx` with a single pause right before script processing (only when
 * the component has a `<script>` tag): yields a thunk returning the script parse requests and
 * accepts an optional replacement `TsFacade` (serving pre-parsed ASTs from a batch).
 */
function* svelte2tsxSteps(svelte, options) {
    var _a;
    let ts = options.typescript;
    if (!ts) {
        throw new Error('svelte2tsx: no TypeScript implementation (`typescript` option) given');
    }
    options.mode = options.mode || 'ts';
    options.version = options.version || VERSION;
    const str = new MagicString(svelte);
    const spanMapGenerator = options.generateSpanMapping
        ? new SpanMapGenerator(svelte, { declarationMode: options.mode === 'dts' })
        : undefined;
    const rewriteExternalImportsOptions = options.rewriteExternalImports && options.filename
        ? {
            sourcePath: options.filename,
            generatedPath: options.rewriteExternalImports.generatedPath,
            workspacePath: options.rewriteExternalImports.workspacePath
        }
        : undefined;
    const basename = path__default.basename(options.filename || '');
    const svelte5Plus = Number(options.version[0]) > 4;
    const emitJsDoc = (_a = options === null || options === void 0 ? void 0 : options.emitJsDoc) !== null && _a !== void 0 ? _a : false;
    // process the htmlx as a svelte template
    let { isTsFile, htmlAst, moduleScriptTag, scriptTag, rootSnippets, slots, uses$$props, uses$$slots, uses$$restProps, events, componentDocumentation, resolvedStores, usesAccessors, isRunes } = processSvelteTemplate(ts, str, options.parse || parse, {
        ...options,
        svelte5Plus,
        rewriteExternalImports: rewriteExternalImportsOptions,
        spanMapGenerator
    });
    if (moduleScriptTag || scriptTag) {
        const scriptTs = (yield () => collectScriptParseRequests(ts, str.original, moduleScriptTag, scriptTag));
        if (scriptTs) {
            ts = scriptTs;
        }
    }
    /* Rearrange the script tags so that module is first, and instance second followed finally by the template
     * This is a bit convoluted due to some trouble I had with magic string. A simple str.move(start,end,0) for each script wasn't enough
     * since if the module script was already at 0, it wouldn't move (which is fine) but would mean the order would be swapped when the script tag tried to move to 0
     * In this case we instead have to move it to moduleScriptTag.end. We track the location for the script move in the MoveInstanceScriptTarget var
     */
    let instanceScriptTarget = 0;
    let moduleAst;
    if (moduleScriptTag) {
        moduleAst = createModuleAst(ts, str, moduleScriptTag);
        if (moduleScriptTag.start != 0) {
            //move our module tag to the top
            str.move(moduleScriptTag.start, moduleScriptTag.end, 0);
        }
        else {
            //since our module script was already at position 0, we need to move our instance script tag to the end of it.
            instanceScriptTarget = moduleScriptTag.end;
        }
    }
    const renderFunctionStart = scriptTag
        ? str.original.lastIndexOf('>', scriptTag.content.start) + 1
        : instanceScriptTarget;
    const implicitStoreValues = new ImplicitStoreValues(ts, resolvedStores, renderFunctionStart, svelte5Plus, spanMapGenerator);
    //move the instance script and process the content
    let exportedNames = new ExportedNames(ts, str, 0, basename, isTsFile, svelte5Plus, isRunes, emitJsDoc);
    let generics = new Generics(ts, str, 0, { attributes: [] });
    let uses$$SlotsInterface = false;
    let hasTopLevelAwait = false;
    if (scriptTag) {
        //ensure it is between the module script and the rest of the template (the variables need to be declared before the jsx template)
        if (scriptTag.start != instanceScriptTarget) {
            str.move(scriptTag.start, scriptTag.end, instanceScriptTarget);
        }
        const res = processInstanceScriptContent(ts, str, scriptTag, events, implicitStoreValues, options.mode, moduleAst, isTsFile, basename, svelte5Plus, isRunes, emitJsDoc, rewriteExternalImportsOptions, spanMapGenerator);
        uses$$props = uses$$props || res.uses$$props;
        uses$$restProps = uses$$restProps || res.uses$$restProps;
        uses$$slots = uses$$slots || res.uses$$slots;
        ({ exportedNames, events, generics, uses$$SlotsInterface, hasTopLevelAwait } = res);
    }
    exportedNames.usesAccessors = usesAccessors;
    if (svelte5Plus) {
        exportedNames.checkGlobalsForRunes(implicitStoreValues.getGlobals());
        if (hasTopLevelAwait) {
            exportedNames.enterRunesMode();
        }
    }
    //wrap the script tag and template content in a function returning the slot and exports
    createRenderFunction({
        str,
        scriptTag,
        scriptDestination: instanceScriptTarget,
        slots,
        events,
        exportedNames,
        uses$$props,
        uses$$restProps,
        uses$$slots,
        uses$$SlotsInterface,
        generics,
        hasTopLevelAwait,
        svelte5Plus,
        isTsFile,
        mode: options.mode,
        emitJsDoc
    });
    // we need to process the module script after the instance script has moved otherwise we get warnings about moving edited items
    if (moduleScriptTag) {
        processModuleScriptTag(ts, str, moduleScriptTag, new ImplicitStoreValues(ts, implicitStoreValues.getAccessedStores(), renderFunctionStart, svelte5Plus, spanMapGenerator), moduleAst, rewriteExternalImportsOptions);
        if (!scriptTag) {
            moduleAst.tsAst.forEachChild((node) => exportedNames.hoistableInterfaces.analyzeModuleScriptNode(node));
        }
    }
    if (moduleScriptTag && rootSnippets.length > 0) {
        exportedNames.hoistableInterfaces.analyzeSnippets(rootSnippets);
    }
    if (moduleScriptTag || scriptTag) {
        let snippetHoistTargetForModule = 0;
        if (rootSnippets.length) {
            if (scriptTag) {
                snippetHoistTargetForModule = scriptTag.start + 1; // +1 because imports are also moved at that position, and we want to move interfaces after imports
            }
            else {
                const imports = getTopLevelImports(ts, moduleAst.tsAst);
                const lastImport = imports[imports.length - 1];
                snippetHoistTargetForModule = lastImport
                    ? lastImport.end + moduleAst.astOffset
                    : moduleAst.astOffset;
                str.appendLeft(snippetHoistTargetForModule, '\n');
            }
        }
        for (const [start, end, globals] of rootSnippets) {
            const hoist_to_module = moduleScriptTag &&
                (globals.size === 0 ||
                    [...globals.keys()].every((id) => exportedNames.hoistableInterfaces.isAllowedReference(id)));
            if (hoist_to_module) {
                str.move(start, end, snippetHoistTargetForModule);
            }
            else if (scriptTag) {
                str.move(start, end, renderFunctionStart);
            }
        }
    }
    addComponentExport({
        ts,
        str,
        canHaveAnyProp: !exportedNames.uses$$Props && (uses$$props || uses$$restProps),
        events,
        isTsFile,
        exportedNames,
        usesAccessors,
        usesSlots: slots.size > 0,
        slots,
        uses$$SlotsInterface,
        fileName: options === null || options === void 0 ? void 0 : options.filename,
        componentDocumentation,
        mode: options.mode,
        generics,
        isSvelte5: svelte5Plus,
        hasTopLevelAwait,
        noSvelteComponentTyped: options.noSvelteComponentTyped,
        emitJsDoc,
        spanMapGenerator,
        isolatedDeclarations: options.isolatedDeclarations
    });
    if (options.mode === 'dts') {
        // Prepend the import which is used for TS files
        // TODO replace with SvelteComponent for Svelte 5, keep old for backwards compatibility with Svelte 3
        if (options.noSvelteComponentTyped) {
            str.prepend('import { SvelteComponent } from "svelte"\n' + '\n');
        }
        else {
            str.prepend('import { SvelteComponentTyped } from "svelte"\n' + '\n');
        }
    }
    if (options.shimPaths) {
        // a copy: callers like the content mapper pass the same array to every call
        for (const shimPath of [...options.shimPaths].reverse()) {
            const normalizedPath = shimPath.replace(/\\/g, '/');
            str.prepend(`///<reference path="${normalizedPath}" />\n`);
        }
    }
    if (options.mode === 'dts') {
        // All edits went through `str`, so that the span map describes the returned code. (The
        // string replacements that once removed the TSX template from the output are gone along with
        // that template: the template code is the unchecked `async () => {..}` in the render function.)
        if (spanMapGenerator) {
            const spanMap = spanMapGenerator.generate(str);
            return {
                code: spanMap.code,
                isTsFile,
                spanMappings: spanMap.mappings,
                diagnosticDirectives: spanMap.diagnosticDirectives,
                // not part of the public API
                spanMapIssues: spanMap.issues
            };
        }
        return {
            code: str.toString(),
            isTsFile
        };
    }
    else {
        str.prepend('///<reference types="svelte" />\n');
        const scriptOrModule = scriptTag || moduleScriptTag;
        if (scriptOrModule) {
            const tsCheckComments = extractTsCheckComment(ts, scriptOrModule.content.raw);
            if (tsCheckComments.length > 0) {
                str.prepend(tsCheckComments.join('\n') + '\n');
            }
        }
        if (spanMapGenerator) {
            const spanMap = spanMapGenerator.generate(str);
            return {
                code: spanMap.code,
                isTsFile,
                get map() {
                    return spanMap.generateMap({ hires: true, source: options === null || options === void 0 ? void 0 : options.filename });
                },
                exportedNames: exportedNames.getExportsMap(),
                events: events.createAPI(),
                spanMappings: spanMap.mappings,
                diagnosticDirectives: spanMap.diagnosticDirectives,
                // not part of the public API
                spanMapIssues: spanMap.issues,
                htmlAst
            };
        }
        return {
            code: str.toString(),
            isTsFile,
            get map() {
                return str.generateMap({ hires: true, source: options === null || options === void 0 ? void 0 : options.filename });
            },
            exportedNames: exportedNames.getExportsMap(),
            events: events.createAPI(),
            spanMappings: undefined,
            diagnosticDirectives: undefined,
            spanMapIssues: undefined,
            // not part of the public API so people don't start using it
            htmlAst
        };
    }
}

/**
 * The functions (type guards and helpers) and enums of the TypeScript API that svelte2tsx uses.
 * This is a runtime list so that an implementation can check that it provides all of them.
 */
const facadeMembers = [
    'isArrayBindingPattern',
    'isArrayLiteralExpression',
    'isArrowFunction',
    'isAsExpression',
    'isBinaryExpression',
    'isBindingElement',
    'isBlock',
    'isCallExpression',
    'isClassDeclaration',
    'isComputedPropertyName',
    'isConditionalExpression',
    'isElementAccessExpression',
    'isEnumDeclaration',
    'isExportDeclaration',
    'isExpressionStatement',
    'isForInStatement',
    'isForOfStatement',
    'isForStatement',
    'isFunctionDeclaration',
    'isFunctionExpression',
    'isFunctionLike',
    'isIdentifier',
    'isIfStatement',
    'isImportClause',
    'isImportDeclaration',
    'isImportEqualsDeclaration',
    'isImportSpecifier',
    'isImportTypeNode',
    'isIndexSignatureDeclaration',
    'isInterfaceDeclaration',
    'isIntersectionTypeNode',
    'isLabeledStatement',
    'isLiteralTypeNode',
    'isModuleDeclaration',
    'isNamedExports',
    'isNamedImports',
    'isNamespaceImport',
    'isNumericLiteral',
    'isObjectBindingPattern',
    'isObjectLiteralExpression',
    'isOmittedExpression',
    'isParameter',
    'isParenthesizedExpression',
    'isPropertyAccessExpression',
    'isPropertyAssignment',
    'isPropertyDeclaration',
    'isPropertySignature',
    'isSatisfiesExpression',
    'isShorthandPropertyAssignment',
    'isSourceFile',
    'isSpreadAssignment',
    'isSpreadElement',
    'isStringLiteral',
    'isStringLiteralLike',
    'isTypeAliasDeclaration',
    'isTypeAssertionExpression',
    'isTypeLiteralNode',
    'isTypeQueryNode',
    'isTypeReferenceNode',
    'isVariableDeclaration',
    'isVariableDeclarationList',
    'isVariableStatement',
    'isWhileStatement',
    'SyntaxKind',
    'NodeFlags',
    'ScriptKind',
    'ScriptTarget',
    'createSourceFile',
    'createScanner',
    'forEachChild',
    'forEachLeadingCommentRange',
    'getLeadingCommentRanges',
    'getAllJSDocTagsOfKind',
    'getJSDocTags',
    'getJSDocParameterTags',
    'getJSDocType',
    'getModifiers',
    'canHaveModifiers',
    'isWhiteSpaceLike',
    'isWhiteSpaceSingleLine'
];

export { svelte2tsxSteps as a, facadeMembers as f, internalHelpers as i, svelte2tsx as s };
