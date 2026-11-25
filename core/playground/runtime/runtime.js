// The runtime of Datardo's playground for QuickJS, written by scripts/build-playground-runtime.mjs from
// src/main/playground and core/playground/js. Do not edit: change the sources and run the script again.
(function() {

// core/playground/js/host.ts
	const global$1 = globalThis;
	const host = global$1["__datardoHost"];
	delete global$1["__datardoHost"];

// core/playground/js/timers.ts
	function setTimeout(callback, milliseconds) {
		host.sleep(Math.max(0, Number(milliseconds) || 0), callback);
		return 0;
	}

// \0@oxc-project+runtime@0.156.0/helpers/esm/typeof.js
	function _typeof(o) {
		"@babel/helpers - typeof";
		return _typeof = "function" == typeof Symbol && "symbol" == typeof Symbol.iterator ? function(o) {
			return typeof o;
		} : function(o) {
			return o && "function" == typeof Symbol && o.constructor === Symbol && o !== Symbol.prototype ? "symbol" : typeof o;
		}, _typeof(o);
	}

// \0@oxc-project+runtime@0.156.0/helpers/esm/toPrimitive.js
	function toPrimitive(t, r) {
		if ("object" != _typeof(t) || !t) return t;
		var e = t[Symbol.toPrimitive];
		if (void 0 !== e) {
			var i = e.call(t, r || "default");
			if ("object" != _typeof(i)) return i;
			throw new TypeError("@@toPrimitive must return a primitive value.");
		}
		return ("string" === r ? String : Number)(t);
	}

// \0@oxc-project+runtime@0.156.0/helpers/esm/toPropertyKey.js
	function toPropertyKey(t) {
		var i = toPrimitive(t, "string");
		return "symbol" == _typeof(i) ? i : i + "";
	}

// \0@oxc-project+runtime@0.156.0/helpers/esm/defineProperty.js
	function _defineProperty(e, r, t) {
		return (r = toPropertyKey(r)) in e ? Object.defineProperty(e, r, {
			value: t,
			enumerable: !0,
			configurable: !0,
			writable: !0
		}) : e[r] = t, e;
	}

// src/shared/playground/rewrite.ts
	const resolveName = "__datardoResolve";

// src/features/playground/runtime/methods.ts
	const databaseWords = [
		["getCollection", "getCollection(\"|\")"],
		["getCollectionNames", "getCollectionNames(|)"],
		["getCollectionInfos", "getCollectionInfos({ |})"],
		["getName", "getName(|)"],
		["getSiblingDB", "getSiblingDB(\"|\")"],
		["getMongo", "getMongo(|)"],
		["aggregate", "aggregate([|])"],
		["runCommand", "runCommand({ |})"],
		["adminCommand", "adminCommand({ |})"],
		["stats", "stats(|)"],
		["serverStatus", "serverStatus(|)"],
		["version", "version(|)"],
		["currentOp", "currentOp(|)"],
		["createCollection", "createCollection(\"|\")"],
		["createView", "createView(\"|\", \"\", [])"],
		["dropDatabase", "dropDatabase(|)"]
	];
	const databaseMethods = [...databaseWords.map(([name]) => name), "hostInfo"];
	const collectionWords = [
		["getName", "getName(|)"],
		["getFullName", "getFullName(|)"],
		["find", "find({ |})"],
		["findOne", "findOne({ |})"],
		["aggregate", "aggregate([|])"],
		["countDocuments", "countDocuments({ |})"],
		["count", "count({ |})"],
		["estimatedDocumentCount", "estimatedDocumentCount(|)"],
		["distinct", "distinct(\"|\")"],
		["getIndexes", "getIndexes(|)"],
		["getSearchIndexes", "getSearchIndexes(|)"],
		["stats", "stats(|)"],
		["explain", "explain(|)"],
		["insertOne", "insertOne({ |})"],
		["insertMany", "insertMany([|])"],
		["insert", "insert({ |})"],
		["updateOne", "updateOne({ |}, { $set: { } })"],
		["updateMany", "updateMany({ |}, { $set: { } })"],
		["replaceOne", "replaceOne({ |}, { })"],
		["deleteOne", "deleteOne({ |})"],
		["deleteMany", "deleteMany({ |})"],
		["findOneAndUpdate", "findOneAndUpdate({ |}, { $set: { } })"],
		["findOneAndReplace", "findOneAndReplace({ |}, { })"],
		["findOneAndDelete", "findOneAndDelete({ |})"],
		["bulkWrite", "bulkWrite([|])"],
		["createIndex", "createIndex({ |})"],
		["createIndexes", "createIndexes([|])"],
		["dropIndex", "dropIndex(\"|\")"],
		["dropIndexes", "dropIndexes(|)"],
		["createSearchIndex", "createSearchIndex(\"|\", { })"],
		["updateSearchIndex", "updateSearchIndex(\"|\", { })"],
		["dropSearchIndex", "dropSearchIndex(\"|\")"],
		["drop", "drop(|)"],
		["renameCollection", "renameCollection(\"|\")"]
	];
	const collectionMethods = collectionWords.map(([name]) => name);
	const cursorShapes = [
		"sort",
		"limit",
		"skip",
		"project",
		"projection",
		"hint",
		"collation",
		"comment",
		"maxTimeMS",
		"batchSize",
		"allowDiskUse",
		"pretty",
		"map"
	];
	const cursorReads = [
		"toArray",
		"forEach",
		"hasNext",
		"next",
		"count",
		"itcount",
		"size",
		"explain"
	];
	const missingOnAggregation = /* @__PURE__ */ new Set([
		"hint",
		"collation",
		"comment",
		"allowDiskUse"
	]);
	const documentWrites = /* @__PURE__ */ new Set([
		"insertOne",
		"insertMany",
		"insert",
		"updateOne",
		"updateMany",
		"replaceOne",
		"deleteOne",
		"deleteMany",
		"findOneAndUpdate",
		"findOneAndReplace",
		"findOneAndDelete",
		"bulkWrite"
	]);
	const collectionWrites = /* @__PURE__ */ new Set([
		...documentWrites,
		"createIndex",
		"createIndexes",
		"dropIndex",
		"dropIndexes",
		"createSearchIndex",
		"updateSearchIndex",
		"dropSearchIndex",
		"drop",
		"renameCollection"
	]);

// src/features/aggregate/mongosh/format.ts
	const filterWidth = 70;
	function isObject$1(value) {
		return typeof value === "object" && value !== null && !Array.isArray(value);
	}
	function keyText(key) {
		return /^[A-Za-z_$][\w$]*$/u.test(key) ? key : JSON.stringify(key);
	}
	function hexOfBase64(base64) {
		return Array.from(atob(base64), (character) => character.charCodeAt(0).toString(16).padStart(2, "0")).join("");
	}
	function doubleValueText(digits) {
		const number = Number(digits);
		if (Number.isNaN(number) || !Number.isFinite(number)) return String(number);
		if (Object.is(number, -0)) return "Double(-0)";
		return Number.isInteger(number) ? `Double(${String(number)})` : String(number);
	}
	function longText(digits) {
		return Number.isSafeInteger(Number(digits)) ? `NumberLong(${digits})` : `NumberLong(${JSON.stringify(digits)})`;
	}
	function dateText(inner) {
		const milliseconds = isObject$1(inner) ? inner["$numberLong"] : void 0;
		if (typeof milliseconds !== "string") return;
		const date = new Date(Number(milliseconds));
		return Number.isNaN(date.getTime()) ? `new Date(${milliseconds})` : `ISODate(${JSON.stringify(date.toISOString())})`;
	}
	function binaryText(inner) {
		if (!isObject$1(inner) || typeof inner["base64"] !== "string" || typeof inner["subType"] !== "string") return;
		const subType = parseInt(inner["subType"], 16);
		const hex = subType === 3 || subType === 4 ? hexOfBase64(inner["base64"]) : "";
		if (hex.length === 32) return `UUID("${[
			hex.slice(0, 8),
			hex.slice(8, 12),
			hex.slice(12, 16),
			hex.slice(16, 20),
			hex.slice(20)
		].join("-")}")`;
		return `BinData(${String(subType)}, ${JSON.stringify(inner["base64"])})`;
	}
	function regexText(inner) {
		if (!isObject$1(inner) || typeof inner["pattern"] !== "string") return;
		return `/${inner["pattern"].replace(/\\[\s\S]|\//gu, (part) => part === "/" ? "\\/" : part)}/${typeof inner["options"] === "string" ? inner["options"] : ""}`;
	}
	function timestampText(inner) {
		return isObject$1(inner) ? `Timestamp({ t: ${JSON.stringify(inner["t"])}, i: ${JSON.stringify(inner["i"])} })` : void 0;
	}
	function typedText(value) {
		const keys = Object.keys(value);
		if (keys.length === 2 && typeof value["$code"] === "string" && "$scope" in value) return `Code(${JSON.stringify(value["$code"])}, ${oneLine(value["$scope"] ?? null)})`;
		const [key] = keys;
		const inner = key === void 0 ? void 0 : value[key];
		if (keys.length !== 1 || key === void 0 || inner === void 0) return;
		const string = typeof inner === "string" ? inner : void 0;
		return {
			$oid: () => string === void 0 ? void 0 : `ObjectId(${JSON.stringify(string)})`,
			$numberInt: () => string,
			$numberDouble: () => string === void 0 ? void 0 : doubleValueText(string),
			$numberLong: () => string === void 0 ? void 0 : longText(string),
			$numberDecimal: () => string === void 0 ? void 0 : `NumberDecimal(${JSON.stringify(string)})`,
			$date: () => dateText(inner),
			$binary: () => binaryText(inner),
			$regularExpression: () => regexText(inner),
			$timestamp: () => timestampText(inner),
			$minKey: () => "MinKey()",
			$maxKey: () => "MaxKey()",
			$undefined: () => "undefined",
			$symbol: () => string === void 0 ? void 0 : `BSONSymbol(${JSON.stringify(string)})`,
			$code: () => string === void 0 ? void 0 : `Code(${JSON.stringify(string)})`
		}[key]?.();
	}
	function isTypedValue(value) {
		return isObject$1(value) && typedText(value) !== void 0;
	}
	function isContainer(value) {
		return Array.isArray(value) ? value.length > 0 : isObject$1(value) && Object.keys(value).length > 0 && !typedText(value);
	}
	function oneLine(value) {
		if (value === null || typeof value === "boolean" || typeof value === "number") return String(value);
		if (typeof value === "string") return JSON.stringify(value);
		if (Array.isArray(value)) return `[${value.map(oneLine).join(", ")}]`;
		const object = value;
		const typed = typedText(object);
		if (typed !== void 0) return typed;
		const entries = Object.entries(object);
		return entries.length === 0 ? "{}" : `{ ${entries.map(([key, item]) => `${keyText(key)}: ${oneLine(item)}`).join(", ")} }`;
	}
	function pretty(value, level, width) {
		const single = oneLine(value);
		const pad = "  ".repeat(level);
		if (pad.length + single.length <= width || !isContainer(value)) return single;
		const lines = Array.isArray(value) ? value.map((item) => `${pad}  ${pretty(item, level + 1, width)}`) : Object.entries(value).map(([key, item]) => `${pad}  ${keyText(key)}: ${pretty(item, level + 1, width)}`);
		const [open, close] = Array.isArray(value) ? ["[", "]"] : ["{", "}"];
		return `${open}\n${lines.join(",\n")}\n${pad}${close}`;
	}
	function filter(value) {
		const single = oneLine(value);
		if (single.length <= 70 || !isObject$1(value) || !isContainer(value)) return single;
		return `{\n${Object.entries(value).map(([key, item]) => `  ${keyText(key)}: ${oneLine(item)}`).join(",\n")}\n}`;
	}
	function formattedValue(value, layout) {
		switch (layout.kind) {
			case "one-line": return oneLine(value);
			case "filter": return filter(value);
			case "pretty": return pretty(value, layout.level ?? 0, layout.width);
		}
	}

// src/shared/text-units.ts
	function groupThousands(value) {
		return (value < 0 ? "-" : "") + String(Math.trunc(Math.abs(value))).replace(/\B(?=(\d{3})+(?!\d))/gu, ",");
	}

// src/features/playground/text.ts
	function counted(count, one, many) {
		return `${groupThousands(count)} ${count === 1 ? one : many}`;
	}
	const whatItDoes = "A playground runs what its script says. Dropping a collection or a database is confirmed first; every other write runs as written. Nothing a playground does is recorded in the undo history.";
	const text$1 = {
		show: {
			runAll: "Run all",
			runAllTooltip: "Run the script (Ctrl+Enter). Drops are confirmed first; nothing is recorded in the undo history.",
			stop: "Stop",
			targetTooltip: "Connection and default database of this playground",
			open: "Open…",
			save: "Save",
			run: "Run",
			runStatement: (line) => `Run the statement at line ${String(line)}`,
			toolbar: "Playground",
			editor: "Script",
			runButtons: "Statements",
			results: "Results",
			resultsToolbar: "Results",
			split: "Resize the script and the results",
			failedLine: (line) => `The run failed at line ${String(line)}`
		},
		results: {
			beforeFirstRun: "Run a playground with Ctrl+Enter.",
			whatItDoes,
			readOnly: "The connection is read-only: the script can read, and every write it makes is refused.",
			running: (title, connection, database) => `Running ${title} on ${connection} › ${database}…`,
			summary: (title, connection, database, durationMs) => `${title} · ${connection} › ${database} · ${String(durationMs)} ms`,
			documents: (count) => counted(count, "document", "documents"),
			firstDocuments: (count) => `${counted(count, "document", "documents")} (first ${String(count)}; add .limit() or .toArray() for others)`,
			showing: (shown, count) => `Showing ${String(shown)} of ${String(count)} documents.`,
			noValue: "The script ran; its last statement has no value.",
			noDocuments: "No documents.",
			output: "Output",
			line: (line) => `line ${String(line)}`,
			showLine: "Show the line in the playground",
			table: "Table",
			json: "JSON",
			copy: "Copy",
			copyJson: "Copy as JSON",
			copied: "Copied to the clipboard",
			cancelled: "Cancelled. Operations already sent may still complete on the server.",
			outOfMemory: "The playground's process ended before the script did: it may have run out of memory."
		},
		open: {
			title: "New playground",
			step: (title) => `open the playground ${title}`,
			noConnection: "Add a MongoDB connection first.",
			cannotUndo: "Cannot be undone, and needs none: the tab is closed.",
			firstComment: "// Datardo playground: Ctrl+Enter runs the script (or the selected lines) on the connection shown above.",
			secondComment: "// mongosh syntax; the value of the last expression is shown below, print() and printjson() write to the output."
		},
		openFile: {
			title: "Open playground…",
			dialog: "Open playground",
			filter: "Playgrounds",
			allFiles: "All files",
			step: (path) => `open the playground ${path}`,
			noFile: (path) => `The file ${path} doesn't exist.`,
			tooLarge: (file) => `${file} is too large to open as a playground (over 5 MB).`,
			notText: (file) => `${file} is not a text file.`,
			openFailed: (file, error) => `Could not open ${file}: ${error}`,
			cannotUndo: "Cannot be undone, and needs none: the tab is closed."
		},
		save: {
			title: "Save playground",
			titleAs: "Save playground as…",
			dialog: "Save playground",
			filter: "Playgrounds",
			remember: (path) => `remember the connection and the database of ${path}`,
			failed: (file, error) => `Could not save ${file}: ${error}`,
			cannotUndo: "Cannot be undone from the undo history, which holds writes to documents and keys."
		},
		target: {
			title: "Change playground connection…",
			connection: "Playground connection",
			connectionLine: "Connection the playground runs on",
			database: (connection) => `Default database on ${connection}`,
			databaseLine: "Used until the script calls use(\"…\")",
			otherDatabase: "Other database…",
			defaultDatabase: "Default database",
			databaseName: "Database name",
			required: "Required",
			choose: "Choose",
			current: "current",
			connected: "connected",
			readOnly: "read-only",
			step: (title, connection, database) => `set the playground ${title} to ${connection} › ${database}`,
			notConnected: (connection, error) => `Could not connect to ${connection}: ${error}`,
			cannotUndo: "Cannot be undone, and needs none: it is chosen again."
		},
		run: {
			title: "Run playground",
			selection: "Run selection",
			statement: "Run statement",
			lines: (title, first, last) => first === last ? `${title} (line ${String(first)})` : `${title} (lines ${String(first)}–${String(last)})`,
			step: (title, connection, database) => `run ${title} on ${connection} › ${database}`,
			noPlayground: "Open a playground to run it: New playground creates one.",
			running: "A playground is already running.",
			notConnected: (connection, error) => `Could not connect to ${connection}: ${error}`,
			cannotUndo: "Cannot be undone: the writes of a playground are not recorded in the undo history.",
			work: (title) => `Running ${title}…`,
			logStart: (title, connection, database) => `▶ ${title} on ${connection} › ${database}`,
			logFailed: (message, line) => line === void 0 ? `✖ ${message}` : `✖ ${message} (line ${String(line)})`,
			syntaxError: (message) => `SyntaxError: ${message}`
		},
		stop: {
			title: "Stop playground",
			step: (title) => `stop the run of ${title}`,
			cannotUndo: "Cannot be undone: the writes the script had already made stay, and are not in the undo history."
		},
		writes: {
			readOnly: (method) => `${method}() is not allowed: the connection is read-only.`,
			pipeline: (stage) => `A pipeline with ${stage} is not allowed: the connection is read-only.`,
			command: (name) => `The command ${name} is not allowed: the connection is read-only.`,
			dropCollection: (namespace) => `Drop collection ${namespace}`,
			dropView: (namespace) => `Drop view ${namespace}`,
			dropDatabase: (database) => `Drop database ${database}`,
			dropsAt: (title, line) => `The script of ${title} drops it at line ${String(line)}.`,
			deletesDocuments: (documents, indexes) => `Deletes ${counted(documents, "document", "documents")} and ${counted(indexes, "index", "indexes")}. This cannot be undone.`,
			deletesCollections: (collections) => `Deletes ${counted(collections, "collection", "collections")} with all their documents. This cannot be undone.`,
			viewNotAffected: "The documents of its source collection are not affected. This cannot be undone.",
			cannotUndo: "This cannot be undone.",
			typeToConfirm: (name) => `Type ${name} to confirm`,
			drop: "Drop",
			cancelledCollection: (namespace) => `Dropping ${namespace} was cancelled.`,
			cancelledDatabase: (database) => `Dropping the database ${database} was cancelled.`,
			confirmed: (step) => `${step}: confirmed`,
			cancelled: (step) => `${step}: cancelled`
		},
		sessions: {
			transactionsAborted: (count, why) => count === 1 ? `Note: The transaction still open was aborted ${why}: nothing of it was committed (session.commitTransaction() commits).` : `Note: The ${String(count)} transactions still open were aborted ${why}: nothing of them was committed (session.commitTransaction() commits).`,
			atTheEnd: "at the end of the script",
			afterTheError: "after the error",
			becauseCancelled: "because the run was cancelled",
			sessionsEnded: (count) => count === 1 ? "Note: a session left open was ended." : `Note: ${String(count)} sessions left open were ended.`,
			cancelled: "The run was cancelled.",
			databaseName: "getDatabase(): the database name is a string",
			callback: "withTransaction(): the first argument is a function",
			replicaSet: " — transactions need a replica set or a sharded cluster (a single-node replica set is enough)."
		},
		runtime: {
			switched: (database) => `switched to db ${database}`,
			useName: "use(): the database name is a string",
			notOnCursor: (method) => `cursor.${method}() is not available on this cursor`,
			cursor: "[cursor]",
			mongo: "[Mongo]",
			functionNamed: (name) => `[Function ${name === "" ? "anonymous" : name}]`
		},
		commands: {
			open: "New playground",
			openFile: "Open playground…",
			save: "Save playground",
			saveAs: "Save playground as…",
			target: "Change playground connection…",
			runAll: "Run playground",
			runSelection: "Run selection",
			runStatement: "Run statement",
			stop: "Stop playground"
		}
	};

// src/features/playground/runtime/printing.ts
	const printers = {
		print: "line",
		printjson: "pretty",
		"console.log": "line",
		"console.info": "line",
		"console.warn": "line",
		"console.error": "line",
		"console.dir": "pretty"
	};
	function printedText(value, layout) {
		switch (value.kind) {
			case "string":
			case "text": return value.text;
			case "cursor": return text$1.runtime.cursor;
			case "mongo": return text$1.runtime.mongo;
			case "function": return text$1.runtime.functionNamed(value.name);
			case "value": return formattedValue(value.value, layout === "line" ? { kind: "one-line" } : {
				kind: "pretty",
				width: 76
			});
		}
	}
	function printedLine(values, layout) {
		return values.map((value) => printedText(value, layout)).join(" ");
	}

// src/features/playground/runtime.ts
	const bsonTypes = [
		"ObjectId",
		"ISODate",
		"NumberLong",
		"NumberInt",
		"Int32",
		"Double",
		"NumberDecimal",
		"Decimal128",
		"UUID",
		"BinData",
		"Timestamp",
		"MinKey",
		"MaxKey",
		"Code",
		"EJSON"
	];
	const absentNames = [
		"require",
		"module",
		"exports",
		"process",
		"global",
		"Buffer",
		"fetch",
		"XMLHttpRequest",
		"WebSocket",
		"setTimeout",
		"setInterval",
		"setImmediate",
		"clearTimeout",
		"clearInterval",
		"clearImmediate",
		"queueMicrotask",
		"importScripts"
	];
	const printingNames = Object.keys(printers);
	function useDatabase(name) {
		return typeof name === "string" && name !== "" ? {
			kind: "switched",
			database: name,
			reply: text$1.runtime.switched(name)
		} : {
			kind: "error",
			message: text$1.runtime.useName
		};
	}
	function cursorMethodProblem(cursor, method) {
		const known = cursorShapes.includes(method) || cursorReads.includes(method);
		const missing = cursor.of === "aggregate" && missingOnAggregation.has(method);
		return known && !missing ? void 0 : text$1.runtime.notOnCursor(method);
	}
	function isDatabaseMethod(name, inSession) {
		return databaseMethods.includes(name) || inSession && name === "getSession";
	}
	function isCollectionMethod(name) {
		return collectionMethods.includes(name);
	}
	function dottedCollection(collection, name) {
		return `${collection}.${name}`;
	}

// core/playground/js/vm.ts
	const quickJsOnly = [
		"performance",
		"navigator",
		"gc",
		"os",
		"std",
		"scriptArgs"
	];
	function createContext(context) {
		return context;
	}
	function runInContext(code, context) {
		for (const name of [...absentNames, ...quickJsOnly]) Reflect.deleteProperty(globalThis, name);
		for (const key of Reflect.ownKeys(context)) {
			const descriptor = Object.getOwnPropertyDescriptor(context, key);
			if (descriptor !== void 0) Object.defineProperty(globalThis, key, {
				...descriptor,
				configurable: true
			});
		}
		return host.evaluate(code);
	}

// src/features/playground/results/ending.ts
	function scriptLine(lineInText, firstLine) {
		return lineInText === void 0 ? void 0 : firstLine + lineInText - 1;
	}
	function errorMessage(name, message) {
		return name !== "" && name !== "Error" && !message.startsWith(name) ? `${name}: ${message}` : message;
	}

// src/features/playground/results/table.ts
	function isDocument(value) {
		return typeof value === "object" && value !== null && !Array.isArray(value) && !isTypedValue(value);
	}
	function isDocuments(value) {
		return Array.isArray(value) && value.every(isDocument);
	}

// src/features/playground/results/value.ts
	function resultValue(last) {
		switch (last.kind) {
			case "cursor": return {
				kind: "documents",
				documents: last.documents.slice(0, 200),
				more: last.documents.length > 200
			};
			case "value": return isDocuments(last.value) ? {
				kind: "documents",
				documents: last.value,
				more: false
			} : {
				kind: "value",
				value: last.value
			};
			case "text":
			case "none": return last;
		}
	}

// src/main/playground/environment.ts
	function jsonArguments(args, toJson) {
		let count = args.length;
		while (count > 0 && args[count - 1] === void 0) count -= 1;
		return args.slice(0, count).map((each) => toJson(each));
	}
	const errorLines = /* @__PURE__ */ new WeakMap();
	const errorLabels = /* @__PURE__ */ new WeakMap();
	function scriptError(message, line, labels = []) {
		const error = new Error(message);
		if (line !== void 0) errorLines.set(error, line);
		if (labels.length > 0) {
			errorLabels.set(error, labels);
			Object.defineProperty(error, "errorLabels", {
				value: [...labels],
				enumerable: false
			});
		}
		return error;
	}
	function lineOfError(error) {
		return typeof error === "object" && error !== null ? errorLines.get(error) : void 0;
	}
	function hasLabel(error, label) {
		return typeof error === "object" && error !== null && (errorLabels.get(error) ?? []).includes(label);
	}
	const scriptFile = "playground.js";
	const framePattern = /playground\.js:(\d+):\d+/u;
	function stackLine(stack) {
		const match = framePattern.exec(stack ?? "");
		return match?.[1] === void 0 ? void 0 : Number(match[1]);
	}
	function callingLine() {
		return stackLine((/* @__PURE__ */ new Error()).stack);
	}

// src/main/playground/script-cursor.ts
	const batch = 100;
	const readers = /* @__PURE__ */ new WeakMap();
	function cursorReader(value) {
		return typeof value === "object" && value !== null ? readers.get(value) : void 0;
	}
	var CursorState = class {
		constructor(environment, origin, id) {
			this.environment = environment;
			this.origin = origin;
			this.id = id;
			_defineProperty(this, "shape", []);
			_defineProperty(this, "maps", []);
			_defineProperty(this, "buffer", []);
			_defineProperty(this, "exhausted", false);
		}
		call() {
			const { of, database, collection } = this.origin;
			return {
				id: this.id,
				of,
				database,
				...collection === void 0 ? {} : { collection },
				arguments: this.origin.arguments,
				shape: this.shape
			};
		}
		send(method, args) {
			const { database, collection, session } = this.origin;
			return this.environment.send({
				on: "cursor",
				database,
				...collection === void 0 ? {} : { collection },
				method,
				arguments: args,
				...session === void 0 ? {} : { session },
				cursor: this.call()
			});
		}
		async mapped(documents) {
			const out = [];
			for (const document of documents) {
				let value = document;
				for (const map of this.maps) value = await map(value);
				out.push(value);
			}
			return out;
		}
		async fill() {
			if (this.buffer.length > 0 || this.exhausted) return;
			const read = await this.send("next", [batch]);
			this.buffer.push(...await this.mapped(read.documents));
			this.exhausted = read.exhausted;
		}
	};
	function shaping(state, cursor, method) {
		return (...args) => {
			const problem = cursorMethodProblem({ of: state.origin.of }, method);
			if (problem !== void 0) throw scriptError(problem, state.environment.line());
			if (method === "map") {
				const [map] = args;
				if (typeof map !== "function") throw scriptError("cursor.map() takes a function", state.environment.line());
				state.maps.push(map);
			} else if (method !== "pretty") state.shape.push({
				method,
				arguments: jsonArguments(args, state.environment.json)
			});
			return cursor;
		};
	}
	async function all(state) {
		if (state.buffer.length === 0 && !state.exhausted) {
			const documents = await state.send("toArray", []);
			state.exhausted = true;
			return state.mapped(documents);
		}
		const documents = [];
		for (;;) {
			await state.fill();
			if (state.buffer.length === 0) return documents;
			documents.push(...state.buffer.splice(0));
		}
	}
	async function next(state) {
		await state.fill();
		return state.buffer.shift() ?? null;
	}
	async function hasNext(state) {
		await state.fill();
		return state.buffer.length > 0;
	}
	async function forEach(state, each) {
		if (typeof each !== "function") throw scriptError("cursor.forEach() takes a function", state.environment.line());
		while (await hasNext(state)) await each(state.buffer.shift());
	}
	function reads(state) {
		return {
			toArray: () => all(state),
			next: () => next(state),
			hasNext: () => hasNext(state),
			forEach: (each) => forEach(state, each),
			count: () => state.send("count", []),
			size: () => state.send("count", []),
			itcount: () => state.send("itcount", []),
			explain: (verbosity) => state.send("explain", [typeof verbosity === "string" ? verbosity : "queryPlanner"])
		};
	}
	function explained(environment, origin) {
		return new CursorState(environment, origin, environment.nextCursor()).send("explain", ["executionStats"]);
	}
	function scriptCursor(environment, origin) {
		const state = new CursorState(environment, origin, environment.nextCursor());
		const cursor = {};
		for (const method of cursorShapes) cursor[method] = shaping(state, cursor, method);
		Object.assign(cursor, reads(state));
		cursor[Symbol.asyncIterator] = async function* iterate() {
			while (await hasNext(state)) yield state.buffer.shift();
		};
		environment.kinds.set(cursor, { kind: "cursor" });
		readers.set(cursor, { resultDocuments: async () => {
			const documents = await state.send("toArray", [200 + 1]);
			return state.mapped(documents);
		} });
		return cursor;
	}

// src/main/playground/script-database.ts
	function languageName(key) {
		return typeof key === "symbol" || key === "then" || key === "toJSON" || key === "constructor" || key === "inspect";
	}
	function aggregateArguments(environment, args) {
		const [first, options] = args;
		if (Array.isArray(first)) return jsonArguments([first, options], environment.json);
		return [jsonArguments(args, environment.json)];
	}
	function nameArgument(environment, method, name) {
		if (typeof name !== "string" || name === "") throw scriptError(`${method}(): the name is a string`, environment.line());
		return name;
	}
	function sessionPart(place) {
		return place.session === void 0 ? {} : { session: place.session };
	}
	function explainable(environment, place, collection) {
		const origin = (of, args) => ({
			of,
			database: place.database,
			collection,
			arguments: args,
			...sessionPart(place)
		});
		const value = {
			find: (...args) => explained(environment, origin("find", jsonArguments(args, environment.json))),
			aggregate: (...args) => explained(environment, origin("aggregate", aggregateArguments(environment, args))),
			toString: () => `Explainable(${place.database}.${collection})`
		};
		environment.kinds.set(value, { kind: "explainable" });
		return value;
	}
	function collectionMethod(environment, place, name, method) {
		const cursor = (of, args) => scriptCursor(environment, {
			of,
			database: place.database,
			collection: name,
			arguments: args,
			...sessionPart(place)
		});
		switch (method) {
			case "getName": return () => name;
			case "getFullName": return () => `${place.database}.${name}`;
			case "find": return (...args) => cursor("find", jsonArguments(args, environment.json));
			case "aggregate": return (...args) => cursor("aggregate", aggregateArguments(environment, args));
			case "explain": return () => explainable(environment, place, name);
			default: return (...args) => environment.send({
				on: "collection",
				database: place.database,
				collection: name,
				method,
				arguments: jsonArguments(args, environment.json),
				...sessionPart(place)
			});
		}
	}
	function scriptCollection(environment, place, name) {
		const methods = /* @__PURE__ */ new Map();
		const collection = new Proxy({}, {
			get(_target, key) {
				if (key === "toString") return () => `${place.database}.${name}`;
				if (languageName(key)) return;
				const word = String(key);
				if (!isCollectionMethod(word)) return scriptCollection(environment, place, dottedCollection(name, word));
				const known = methods.get(word) ?? collectionMethod(environment, place, name, word);
				methods.set(word, known);
				return known;
			},
			has: (_target, key) => typeof key === "string" && isCollectionMethod(key)
		});
		environment.kinds.set(collection, {
			kind: "collection",
			database: place.database,
			name
		});
		return collection;
	}
	function databaseMethod(environment, place, method) {
		switch (method) {
			case "getName": return () => place.database;
			case "getCollection": return (name) => scriptCollection(environment, place, nameArgument(environment, "getCollection", name));
			case "getSiblingDB": return (name) => scriptDatabase(environment, {
				...place,
				database: nameArgument(environment, "getSiblingDB", name)
			});
			case "getMongo": return () => environment.objects.mongo();
			case "getSession": return () => place.session === void 0 ? void 0 : environment.objects.session(place.session);
			case "aggregate": return (...args) => scriptCursor(environment, {
				of: "aggregate",
				database: place.database,
				arguments: aggregateArguments(environment, args),
				...sessionPart(place)
			});
			default: return (...args) => environment.send({
				on: "database",
				database: place.database,
				method,
				arguments: jsonArguments(args, environment.json),
				...sessionPart(place)
			});
		}
	}
	function scriptDatabase(environment, place) {
		const inSession = place.session !== void 0;
		const methods = /* @__PURE__ */ new Map();
		const database = new Proxy({}, {
			get(_target, key) {
				if (key === "toString") return () => place.database;
				if (languageName(key)) return;
				const word = String(key);
				if (!isDatabaseMethod(word, inSession)) return scriptCollection(environment, place, word);
				const known = methods.get(word) ?? databaseMethod(environment, place, word);
				methods.set(word, known);
				return known;
			},
			has: (_target, key) => typeof key === "string" && isDatabaseMethod(key, inSession)
		});
		environment.kinds.set(database, {
			kind: "database",
			name: place.database
		});
		return database;
	}

// src/features/playground/sessions.ts
	function databaseNameProblem(name) {
		return typeof name === "string" && name !== "" ? void 0 : text$1.sessions.databaseName;
	}
	const callbackProblem = text$1.sessions.callback;
	function sessionValue(id, inTransaction, hasEnded) {
		return {
			id,
			inTransaction,
			hasEnded
		};
	}

// src/main/playground/script-session.ts
	const retryingMs = 12e4;
	var SessionState = class {
		constructor(environment, number, id) {
			this.environment = environment;
			this.number = number;
			this.id = id;
			_defineProperty(this, "inTransaction", false);
			_defineProperty(this, "ended", false);
		}
		send(method, args = []) {
			return this.environment.send({
				on: "session",
				database: this.environment.current(),
				method,
				arguments: jsonArguments(args, this.environment.json),
				session: this.number
			});
		}
		async start(options) {
			await this.send("startTransaction", [options]);
			this.inTransaction = true;
		}
		async finish(method) {
			const reply = await this.send(method);
			this.inTransaction = false;
			return reply;
		}
		async info(part) {
			return (await this.send("sessionInfo"))?.[part] ?? null;
		}
	};
	async function commitWithRetries(state, until) {
		for (;;) try {
			await state.finish("commitTransaction");
			return "committed";
		} catch (error) {
			if (Date.now() < until && hasLabel(error, "UnknownTransactionCommitResult")) continue;
			if (Date.now() < until && hasLabel(error, "TransientTransactionError")) return "again";
			throw error;
		}
	}
	async function withTransaction(state, session, run, options) {
		if (typeof run !== "function") throw scriptError(callbackProblem, state.environment.line());
		const until = Date.now() + retryingMs;
		for (;;) {
			await state.start(options);
			let value;
			try {
				value = await run(session);
			} catch (error) {
				if (state.inTransaction) await state.finish("abortTransaction");
				if (Date.now() < until && hasLabel(error, "TransientTransactionError")) continue;
				throw error;
			}
			if (!state.inTransaction || await commitWithRetries(state, until) === "committed") return value;
		}
	}
	function sessionMethods(state, session) {
		const { environment } = state;
		return {
			getDatabase: (name) => {
				const problem = databaseNameProblem(typeof name === "string" ? name : null);
				if (problem !== void 0) throw scriptError(problem, environment.line());
				return scriptDatabase(environment, {
					database: name,
					session: state.number
				});
			},
			startTransaction: (options) => state.start(options),
			commitTransaction: () => state.finish("commitTransaction"),
			abortTransaction: () => state.finish("abortTransaction"),
			withTransaction: (run, options) => withTransaction(state, session, run, options),
			endSession: async () => {
				await state.send("endSession");
				state.ended = true;
				state.inTransaction = false;
			},
			inTransaction: () => state.inTransaction,
			hasEnded: () => state.ended,
			getSessionId: () => state.info("id"),
			getClusterTime: () => state.info("clusterTime"),
			getOperationTime: () => state.info("operationTime"),
			getMongo: () => environment.objects.mongo()
		};
	}
	function scriptSession(environment, started) {
		const state = new SessionState(environment, started.number, started.id);
		const session = {};
		Object.assign(session, sessionMethods(state, session));
		environment.kinds.set(session, {
			kind: "session",
			describe: () => sessionValue(environment.json(state.id), state.inTransaction, state.ended)
		});
		return session;
	}
	function scriptMongo(environment, sessions) {
		const send = (method, args) => environment.send({
			on: "mongo",
			database: environment.current(),
			method,
			arguments: jsonArguments(args, environment.json)
		});
		const mongo = {
			startSession: async (options) => {
				const started = await send("startSession", [options]);
				const session = scriptSession(environment, started);
				sessions.set(started.number, session);
				return session;
			},
			getDB: (name) => {
				if (typeof name !== "string" || name === "") throw scriptError("getDB(): the database name is a string", environment.line());
				return scriptDatabase(environment, { database: name });
			},
			getDBNames: () => send("getDBNames", []),
			getDBs: (options) => send("getDBs", [options]),
			toString: () => "[Mongo]"
		};
		environment.kinds.set(mongo, { kind: "mongo" });
		return mongo;
	}

// core/playground/js/crypto.ts
	const base64Digits = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
	var Bytes = class extends Uint8Array {
		readUIntBE(offset, length) {
			let value = 0;
			for (let index = offset; index < offset + length; index += 1) value = value * 256 + (this[index] ?? 0);
			return value;
		}
		toString(encoding) {
			if (encoding === "hex") return Array.from(this, (byte) => byte.toString(16).padStart(2, "0")).join("");
			if (encoding === "base64") return base64(this);
			return super.toString();
		}
	};
	function base64(bytes) {
		let out = "";
		for (let index = 0; index < bytes.length; index += 3) {
			const first = bytes[index] ?? 0;
			const second = bytes[index + 1];
			const third = bytes[index + 2];
			const group = first << 16 | (second ?? 0) << 8 | (third ?? 0);
			out += base64Digits.charAt(group >> 18 & 63);
			out += base64Digits.charAt(group >> 12 & 63);
			out += second === void 0 ? "=" : base64Digits.charAt(group >> 6 & 63);
			out += third === void 0 ? "=" : base64Digits.charAt(group & 63);
		}
		return out;
	}
	function randomBytes(size) {
		const bytes = new Bytes(size);
		bytes.set(host.random(size));
		return bytes;
	}

// src/features/aggregate/mongosh/helpers.ts
	var HelperProblem = class extends Error {};
	function isObject(value) {
		return typeof value === "object" && value !== null && !Array.isArray(value);
	}
	function numberText(value) {
		if (typeof value === "string") return value.trim();
		if (!isObject(value)) return;
		const inner = value["$numberInt"] ?? value["$numberLong"] ?? value["$numberDouble"];
		return typeof inner === "string" ? inner : void 0;
	}
	function text(value, helper) {
		if (typeof value !== "string") throw new HelperProblem(`${helper} needs a text in quotes`);
		return value;
	}
	function wholeText(value, helper) {
		const digits = numberText(value);
		if (digits === void 0 || !/^[-+]?\d+$/u.test(digits)) throw new HelperProblem(`${helper} needs a whole number`);
		return BigInt(digits).toString();
	}
	function hexOf(value, length, helper) {
		const hex = value.replaceAll("-", "");
		if (hex.length !== length || !/^[0-9a-fA-F]*$/u.test(hex)) throw new HelperProblem(`${helper} needs ${String(length)} hexadecimal digits`);
		return hex.toLowerCase();
	}
	function base64OfHex(hex) {
		const bytes = hex.match(/../gu) ?? [];
		return btoa(bytes.map((pair) => String.fromCharCode(parseInt(pair, 16))).join(""));
	}
	function binary(base64, subType) {
		return { $binary: {
			base64,
			subType: subType.toString(16).padStart(2, "0")
		} };
	}
	function subTypeOf(value, helper) {
		const subType = Number(wholeText(value, helper));
		if (subType < 0 || subType > 255) throw new HelperProblem(`${helper} needs a subtype from 0 to 255`);
		return subType;
	}
	function doubleText(value) {
		if (Object.is(value, -0)) return "-0.0";
		return Number.isInteger(value) ? value.toFixed(1) : String(value);
	}
	function utcText(value) {
		return /^\d{4}-\d{2}-\d{2}T[\d:.]+$/u.test(value.trim()) ? `${value.trim()}Z` : value;
	}
	function dateValue(milliseconds) {
		return { $date: { $numberLong: String(Math.trunc(milliseconds)) } };
	}
	function date(args, makers, helper) {
		const [first] = args;
		if (first === void 0) {
			if (makers.now === void 0) throw new HelperProblem(`${helper}() needs the current time`);
			return dateValue(makers.now);
		}
		if (typeof first === "string") {
			const time = new Date(utcText(first)).getTime();
			if (Number.isNaN(time)) throw new HelperProblem(`Invalid date: ${JSON.stringify(first)}`);
			return dateValue(time);
		}
		return dateValue(Number(wholeText(first, helper)));
	}
	function decimal(value) {
		const digits = numberText(value);
		if (digits === void 0 || !/^([-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?|NaN|[-+]?Infinity)$/u.test(digits)) throw new HelperProblem("NumberDecimal needs a number");
		return { $numberDecimal: digits };
	}
	function double(value) {
		const digits = numberText(value);
		const number = digits === void 0 || digits === "" ? NaN : Number(digits);
		if (Number.isNaN(number) && digits !== "NaN") throw new HelperProblem("Double needs a number");
		return { $numberDouble: doubleText(number) };
	}
	function int32(value) {
		const whole = Number(wholeText(value, "NumberInt"));
		if (whole < -2147483648 || whole > 2147483647) throw new HelperProblem("NumberInt needs a number from -2147483648 to 2147483647");
		return { $numberInt: String(whole) };
	}
	function timestamp(args) {
		const [first, second] = args;
		const [t, i] = isObject(first) ? [first["t"], first["i"]] : [first, second];
		return { $timestamp: {
			t: Number(wholeText(t, "Timestamp")),
			i: Number(wholeText(i, "Timestamp"))
		} };
	}
	function dbRef(args) {
		const [collection, id, database] = args;
		const reference = {
			$ref: text(collection, "DBRef"),
			$id: id ?? null
		};
		return database === void 0 ? reference : {
			...reference,
			$db: text(database, "DBRef")
		};
	}
	function code(args) {
		const [source, scope] = args;
		return scope === void 0 ? { $code: text(source, "Code") } : {
			$code: text(source, "Code"),
			$scope: scope
		};
	}
	function objectId(args, makers) {
		const [first] = args;
		if (first !== void 0) return { $oid: hexOf(text(first, "ObjectId"), 24, "ObjectId") };
		if (makers.newId === void 0) throw new HelperProblem("ObjectId() needs a new id");
		return { $oid: makers.newId() };
	}
	const helpers = {
		ObjectId: objectId,
		ISODate: (args, makers) => date(args, makers, "ISODate"),
		Date: (args, makers) => date(args, makers, "Date"),
		NumberLong: ([value]) => ({ $numberLong: wholeText(value, "NumberLong") }),
		Long: ([value]) => ({ $numberLong: wholeText(value, "Long") }),
		NumberInt: ([value]) => int32(value),
		Int32: ([value]) => int32(value),
		Double: ([value]) => double(value),
		NumberDecimal: ([value]) => decimal(value),
		Decimal128: ([value]) => decimal(value),
		UUID: ([value]) => binary(base64OfHex(hexOf(text(value, "UUID"), 32, "UUID")), 4),
		BinData: ([subType, data]) => binary(text(data, "BinData"), subTypeOf(subType, "BinData")),
		HexData: ([subType, data]) => binary(base64OfHex(text(data, "HexData").toLowerCase()), subTypeOf(subType, "HexData")),
		MD5: ([value]) => binary(base64OfHex(hexOf(text(value, "MD5"), 32, "MD5")), 5),
		Timestamp: (args) => timestamp(args),
		MinKey: () => ({ $minKey: 1 }),
		MaxKey: () => ({ $maxKey: 1 }),
		DBRef: (args) => dbRef(args),
		Code: (args) => code(args),
		BSONSymbol: ([value]) => ({ $symbol: text(value, "BSONSymbol") })
	};
	function helperValue(name, args, makers) {
		const helper = helpers[name];
		if (helper === void 0) throw new HelperProblem(`${name} is not a helper of mongosh syntax`);
		return helper(args, makers);
	}

// src/main/playground/values.ts
	function jsonObject(value) {
		return typeof value === "object" && value !== null && !Array.isArray(value) ? value : void 0;
	}
	var BsonValue = class BsonValue {
		constructor(json) {
			this.json = json;
		}
		get wrapper() {
			return Object.keys(this.json)[0] ?? "";
		}
		valueOf() {
			const inner = this.json[this.wrapper];
			switch (this.wrapper) {
				case "$numberLong":
				case "$numberDouble":
				case "$numberInt":
				case "$numberDecimal": return Number(inner);
				default: return this;
			}
		}
		toString() {
			const inner = this.json[this.wrapper];
			return typeof inner === "string" ? inner : JSON.stringify(this.json);
		}
		toHexString() {
			return this.toString();
		}
		get str() {
			return this.toString();
		}
		getTimestamp() {
			return /* @__PURE__ */ new Date(parseInt(this.toString().slice(0, 8), 16) * 1e3);
		}
		equals(other) {
			return other instanceof BsonValue && JSON.stringify(other.json) === JSON.stringify(this.json);
		}
		get t() {
			return this.timestampPart("t");
		}
		get i() {
			return this.timestampPart("i");
		}
		toJSON() {
			return this.json;
		}
		timestampPart(part) {
			const inner = this.json["$timestamp"];
			const value = jsonObject(inner)?.[part];
			return typeof value === "number" ? value : void 0;
		}
	};
	var NotBson = class extends Error {
		constructor(message) {
			super(message);
			this.name = "TypeError";
		}
	};
	function isDate(value) {
		return Object.prototype.toString.call(value) === "[object Date]";
	}
	function isRegExp(value) {
		return Object.prototype.toString.call(value) === "[object RegExp]";
	}
	function numberJson(value) {
		return Number.isInteger(value) && !Object.is(value, -0) && value >= -2147483648 && value <= 2147483647 ? { $numberInt: String(value) } : { $numberDouble: doubleText(value) };
	}
	function regExpJson(value) {
		return { $regularExpression: {
			pattern: value.source,
			options: value.flags.split("").sort().join("")
		} };
	}
	function objectJson(value, seen, runtimeName) {
		if (value instanceof BsonValue) return value.json;
		if (isDate(value)) return dateValue(value.getTime());
		if (isRegExp(value)) return regExpJson(value);
		const name = runtimeName(value);
		if (name !== void 0) throw new NotBson(`${name} is not a value that can be sent to the database`);
		if (seen.has(value)) throw new NotBson("Converting circular structure to BSON");
		seen.add(value);
		try {
			if (Array.isArray(value)) return value.map((each) => scriptJson(each, seen, runtimeName) ?? null);
			const fields = {};
			for (const [key, each] of Object.entries(value)) {
				const json = scriptJson(each, seen, runtimeName);
				if (json !== void 0) fields[key] = json;
			}
			return fields;
		} finally {
			seen.delete(value);
		}
	}
	function scriptJson(value, seen, runtimeName) {
		switch (typeof value) {
			case "undefined": return;
			case "boolean":
			case "string": return value;
			case "number": return numberJson(value);
			case "bigint": return { $numberLong: value.toString() };
			case "object": return value === null ? null : objectJson(value, seen, runtimeName);
			case "function": throw new NotBson(`The function ${value.name === "" ? "(anonymous)" : value.name} is not a value of BSON`);
			case "symbol": throw new NotBson("A symbol is not a value of BSON");
		}
	}
	function toJson(value, runtimeName = () => void 0) {
		return scriptJson(value, /* @__PURE__ */ new Set(), runtimeName) ?? null;
	}
	const regExpFlags = /^[imsu]*$/u;
	function typedScriptValue(json) {
		const wrapper = Object.keys(json)[0] ?? "";
		const inner = json[wrapper];
		switch (wrapper) {
			case "$numberInt": return Number(inner);
			case "$numberDouble": {
				const number = Number(inner);
				return Number.isInteger(number) || !Number.isFinite(number) ? new BsonValue(json) : number;
			}
			case "$date": {
				const milliseconds = jsonObject(inner)?.["$numberLong"] ?? inner;
				return new Date(Number(milliseconds));
			}
			case "$regularExpression": {
				const { pattern, options } = jsonObject(inner) ?? {};
				return typeof pattern === "string" && typeof options === "string" && regExpFlags.test(options) ? new RegExp(pattern, options) : new BsonValue(json);
			}
			default: return new BsonValue(json);
		}
	}
	function scriptValue(json) {
		if (Array.isArray(json)) return json.map(scriptValue);
		if (typeof json !== "object" || json === null) return json;
		if (isTypedValue(json)) return typedScriptValue(json);
		return Object.fromEntries(Object.entries(json).map(([key, value]) => [key, scriptValue(value)]));
	}
	let counter = randomBytes(3).readUIntBE(0, 3);
	const machine = randomBytes(5).toString("hex");
	function newObjectId(now) {
		counter = (counter + 1) % 16777216;
		return `${Math.floor(now / 1e3).toString(16).padStart(8, "0")}${machine}${counter.toString(16).padStart(6, "0")}`;
	}
	function helperArgument(value) {
		if (typeof value === "number" && Number.isInteger(value)) return String(value);
		if (typeof value === "object" && value !== null && !Array.isArray(value) && !(value instanceof BsonValue)) {
			if (Object.prototype.toString.call(value) === "[object Object]") return Object.fromEntries(Object.entries(value).map(([key, each]) => [key, helperArgument(each)]));
		}
		return toJson(value);
	}
	function bsonTypeValue(name, args) {
		const now = Date.now();
		const given = args.filter((each) => each !== void 0).map(helperArgument);
		if ((name === "UUID" && given.length === 0 ? null : void 0) === null) return new BsonValue({ $binary: {
			base64: uuidBase64(),
			subType: "04"
		} });
		const json = helperValue(name, given, {
			now,
			newId: () => newObjectId(now)
		});
		return name === "ISODate" ? scriptValue(json) : new BsonValue(json);
	}
	function uuidBase64() {
		const bytes = randomBytes(16);
		bytes[6] = (bytes[6] ?? 0) & 15 | 64;
		bytes[8] = (bytes[8] ?? 0) & 63 | 128;
		return bytes.toString("base64");
	}
	function extendedJson(runtimeName) {
		return {
			stringify: (value, _replacer, space) => JSON.stringify(toJson(value, runtimeName), null, space),
			parse: (text) => scriptValue(JSON.parse(text)),
			serialize: (value) => toJson(value, runtimeName),
			deserialize: (json) => scriptValue(json)
		};
	}

// src/main/playground/script.ts
	function runtimeNameOf(kinds) {
		return (value) => {
			const kind = kinds.get(value);
			if (kind === void 0) return;
			switch (kind.kind) {
				case "database": return `The database ${kind.name}`;
				case "collection": return `The collection ${kind.database}.${kind.name}`;
				case "cursor":
				case "explainable":
				case "mongo":
				case "session": return `A ${kind.kind}`;
			}
		};
	}
	var ScriptRun = class {
		constructor(start, post) {
			this.start = start;
			this.post = post;
			_defineProperty(this, "pending", /* @__PURE__ */ new Map());
			_defineProperty(this, "kinds", /* @__PURE__ */ new WeakMap());
			_defineProperty(this, "sessions", /* @__PURE__ */ new Map());
			_defineProperty(this, "runtimeName", runtimeNameOf(this.kinds));
			_defineProperty(this, "current", void 0);
			_defineProperty(this, "lastLine", void 0);
			_defineProperty(this, "calls", 0);
			_defineProperty(this, "cursors", 0);
			_defineProperty(this, "database", void 0);
			_defineProperty(this, "mongo", void 0);
			_defineProperty(this, "environment", void 0);
			this.current = start.database;
			this.environment = {
				send: (call) => this.send(call),
				kinds: this.kinds,
				nextCursor: () => this.cursors += 1,
				current: () => this.current,
				line: () => this.line(),
				json: (value) => toJson(value, this.runtimeName),
				objects: {
					mongo: () => this.mongo,
					session: (number) => this.sessions.get(number)
				}
			};
			this.mongo = scriptMongo(this.environment, this.sessions);
			this.database = scriptDatabase(this.environment, { database: this.current });
		}
		line() {
			const line = scriptLine(callingLine(), this.start.firstLine);
			this.lastLine = line ?? this.lastLine;
			return this.lastLine;
		}
		send(parts) {
			const line = this.line();
			this.calls += 1;
			const id = this.calls;
			const call = {
				...parts,
				scriptDatabase: this.current,
				...line === void 0 ? {} : { line }
			};
			return new Promise((resolve, reject) => {
				this.pending.set(id, {
					resolve,
					reject,
					line
				});
				this.post({
					kind: "call",
					id,
					call
				});
			});
		}
		receive(message) {
			const pending = this.pending.get(message.id);
			if (pending === void 0) return;
			this.pending.delete(message.id);
			if (message.kind === "reply") pending.resolve(scriptValue(message.value));
			else pending.reject(scriptError(message.error.message, message.error.line ?? pending.line, message.labels ?? []));
		}
		use(name) {
			const answer = useDatabase(name);
			if (answer.kind === "error") throw scriptError(answer.message, this.line());
			this.current = answer.database;
			this.database = scriptDatabase(this.environment, { database: this.current });
			return answer.reply;
		}
		printed(value) {
			if (typeof value === "string") return {
				kind: "string",
				text: value
			};
			if (typeof value === "function") return {
				kind: "function",
				name: value.name
			};
			const kind = typeof value === "object" && value !== null ? this.kinds.get(value) : void 0;
			switch (kind?.kind) {
				case "cursor": return { kind: "cursor" };
				case "mongo": return { kind: "mongo" };
				case "session": return {
					kind: "value",
					value: kind.describe()
				};
				case "database":
				case "collection":
				case "explainable": return {
					kind: "string",
					text: String(value)
				};
				case void 0:
			}
			try {
				return {
					kind: "value",
					value: toJson(value, this.runtimeName)
				};
			} catch (error) {
				if (error instanceof NotBson) return {
					kind: "text",
					text: String(value)
				};
				throw error;
			}
		}
		print(layout) {
			return (...values) => {
				this.post({
					kind: "print",
					line: printedLine(values.map((value) => this.printed(value)), layout)
				});
			};
		}
		async lastValue(value) {
			if (value === void 0) return { kind: "none" };
			if (typeof value === "string") return {
				kind: "text",
				text: value
			};
			const reader = cursorReader(value);
			if (reader !== void 0) return resultValue({
				kind: "cursor",
				documents: (await reader.resultDocuments()).map((each) => this.json(each))
			});
			const printed = this.printed(value);
			switch (printed.kind) {
				case "value": return resultValue({
					kind: "value",
					value: printed.value
				});
				case "string":
				case "text": return {
					kind: "text",
					text: printed.text
				};
				case "cursor":
				case "mongo":
				case "function": return {
					kind: "text",
					text: printedLine([printed], "line")
				};
			}
		}
		json(value) {
			return toJson(value, this.runtimeName);
		}
		error(thrown) {
			const isError = typeof thrown === "object" && thrown !== null && "message" in thrown;
			const name = isError && "name" in thrown && typeof thrown.name === "string" ? thrown.name : "";
			const message = isError ? String(thrown.message) : String(thrown);
			const stack = isError && "stack" in thrown && typeof thrown.stack === "string" ? thrown.stack : void 0;
			const line = lineOfError(thrown) ?? scriptLine(stackLine(stack), this.start.firstLine);
			return {
				message: errorMessage(name, message),
				...line === void 0 ? {} : { line }
			};
		}
	};
	function sleep(milliseconds) {
		const wait = Math.max(0, Number(milliseconds) || 0);
		return new Promise((resolve) => {
			setTimeout(resolve, wait);
		});
	}
	function contextOf(run) {
		const bson = Object.fromEntries(bsonTypes.filter((name) => name !== "EJSON").map((name) => [name, function bsonType(...args) {
			return bsonTypeValue(name, args);
		}]));
		const context = {
			use: (name) => run.use(name),
			print: run.print("line"),
			printjson: run.print("pretty"),
			console: {
				log: run.print("line"),
				info: run.print("line"),
				warn: run.print("line"),
				error: run.print("line"),
				dir: run.print("pretty")
			},
			sleep,
			...bson,
			EJSON: extendedJson(run.runtimeName),
			[resolveName]: (value) => value
		};
		let replaced;
		Object.defineProperty(context, "db", {
			get: () => replaced === void 0 ? run.database : replaced.value,
			set: (value) => {
				replaced = { value };
			},
			enumerable: true
		});
		return createContext(context, { codeGeneration: {
			strings: true,
			wasm: false
		} });
	}
	function runScript(start, post) {
		const run = new ScriptRun(start, post);
		(async () => {
			try {
				const value = await runInContext(start.code, contextOf(run), { filename: scriptFile });
				post({
					kind: "done",
					value: await run.lastValue(value),
					database: run.current
				});
			} catch (thrown) {
				post({
					kind: "failed",
					error: run.error(thrown),
					database: run.current
				});
			}
		})();
		return (message) => {
			if (message.kind !== "start") run.receive(message);
		};
	}

// core/playground/js/entry.ts
	const global = globalThis;
	global["__datardoRuntime"] = { start(message) {
		delete global["__datardoRuntime"];
		const start = JSON.parse(message);
		if (start.kind !== "start") throw new Error("The first message of a run is start");
		const receive = runScript(start, (out) => {
			host.post(JSON.stringify(out));
		});
		return (text) => {
			receive(JSON.parse(text));
		};
	} };

})();
