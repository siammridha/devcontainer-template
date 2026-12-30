// Reads a Lookout window through the accessibility API in this process, one request per element, so a whole window takes one osascript call.
// osascript -l JavaScript test-ax.js COMMAND PID WINDOW [ROLE NAME]
// dump: role, value, name, x, y, width, height of every element, tab-separated, like System Events' entire contents.
// find: "x y", the centre of each element with ROLE ("*" for any) whose value or name is NAME.
// value: the value of the first element with ROLE whose name is NAME.
// rect: "x y width height" of the first element with ROLE ("*" for any) whose value or name is NAME.
// badge: the value description, such as a rail badge count, of the first element with ROLE whose name is NAME.
// label: the name of the first element with ROLE whose name or id is NAME.
// enabled: true or false, whether the first element with ROLE whose name or id is NAME can be used.
// rows: each code row's text, top to bottom.
// selected: the path of each selected row of the Files tree, top to bottom.
// menu: title, x, y, width, height of each item of the open pop-up menu (WINDOW is ignored).
// press: presses the first element with ROLE whose name is NAME; prints "pressed", "press failed: CODE" or "not found".
ObjC.import('ApplicationServices');

const ATTRS = ['AXRole', 'AXValue', 'AXDescription', 'AXRoleDescription', 'AXPosition', 'AXSize', 'AXChildren', 'AXTitle', 'AXIdentifier', 'AXValueDescription'];

function read(el) {
	const out = Ref();
	if ($.AXUIElementCopyMultipleAttributeValues(el, $(ATTRS), 0, out) !== 0) return null;
	const vals = ObjC.castRefToObject(out[0]);
	const got = {};
	ATTRS.forEach((a, i) => {
		const v = vals.objectAtIndex(i);
		if (v.isKindOfClass($.NSString)) got[a] = v.js;
		else if (v.isKindOfClass($.NSNumber)) got[a] = String(v.js);
		else if (v.isKindOfClass($.NSArray)) got[a] = v;
		else {
			// Points, sizes and errors are AXValues, which the bridge only shows through their description.
			const d = v.description.js;
			const m = d.match(/(?:x|w):(-?[\d.]+) (?:y|h):(-?[\d.]+)/);
			if (m) got[a] = [Number(m[1]), Number(m[2])];
		}
	});
	return got;
}

function walk(el, visit) {
	const e = read(el);
	if (!e) return false;
	if (e.AXPosition && e.AXSize && visit(el, e)) return true;
	const kids = e.AXChildren;
	if (kids) for (let i = 0; i < kids.count; i++) if (walk(kids.objectAtIndex(i), visit)) return true;
	return false;
}

function windowOf(pid, title) {
	const app = $.AXUIElementCreateApplication(pid);
	const out = Ref();
	if ($.AXUIElementCopyAttributeValue(app, $('AXWindows'), out) !== 0) return null;
	const wins = ObjC.castRefToObject(out[0]);
	for (let i = 0; i < wins.count; i++) {
		const w = wins.objectAtIndex(i);
		const t = Ref();
		if ($.AXUIElementCopyAttributeValue(w, $('AXTitle'), t) === 0 && ObjC.castRefToObject(t[0]).js === title) return w;
	}
	return null;
}

// System Events gives a value's text as "missing value" when there is none, and the role's description when there is no name.
const text = (e) => (e.AXValue === undefined ? 'missing value' : String(e.AXValue).replace(/[\r\n]+/g, ' '));
const name = (e) => e.AXDescription || e.AXRoleDescription || '';
// A name can also be the element's accessibility id, such as toolbar.container.
const named = (e, n) => name(e) === n || e.AXIdentifier === n;
const is = (e, role, n) => (role === '*' || e.AXRole === role) && (text(e) === n || named(e, n));

function run(argv) {
	const [cmd, pid, title, role, n] = argv;
	const lines = [];
	if (cmd === 'menu') {
		// A pop-up menu is not among the app's accessibility children, so it is found through its window-server window (layer 101) and the element at its middle.
		ObjC.import('CoreGraphics');
		const wins = ObjC.castRefToObject($.CGWindowListCopyWindowInfo(1, 0));
		for (let i = 0; i < wins.count; i++) {
			const w = wins.objectAtIndex(i);
			if (Number(w.objectForKey('kCGWindowOwnerPID').js) !== Number(pid) || Number(w.objectForKey('kCGWindowLayer').js) !== 101) continue;
			const b = w.objectForKey('kCGWindowBounds');
			const at = Ref();
			const x = Number(b.objectForKey('X').js) + Number(b.objectForKey('Width').js) / 2;
			const y = Number(b.objectForKey('Y').js) + Number(b.objectForKey('Height').js) / 2;
			if ($.AXUIElementCopyElementAtPosition($.AXUIElementCreateSystemWide(), x, y, at) !== 0) continue;
			let el = ObjC.castRefToObject(at[0]);
			for (let up = 0; up < 5 && el; up++) {
				const e = read(el);
				if (e && e.AXRole === 'AXMenu') {
					walk(el, (k, m) => { if (m.AXRole === 'AXMenuItem' && m.AXTitle) lines.push([m.AXTitle, ...m.AXPosition, ...m.AXSize].join('\t')); });
					break;
				}
				const p = Ref();
				el = $.AXUIElementCopyAttributeValue(el, $('AXParent'), p) === 0 ? ObjC.castRefToObject(p[0]) : null;
			}
		}
		return lines.join('\n');
	}
	const win = windowOf(Number(pid), title);
	if (!win) return cmd === 'press' ? 'not found' : '';
	if (cmd === 'dump') {
		walk(win, (el, e) => { lines.push([e.AXRole, text(e), name(e), ...e.AXPosition, ...e.AXSize, e.AXIdentifier || ''].join('\t')); });
	} else if (cmd === 'find') {
		walk(win, (el, e) => { if (is(e, role, n)) lines.push(`${Math.trunc(e.AXPosition[0] + e.AXSize[0] / 2)} ${Math.trunc(e.AXPosition[1] + e.AXSize[1] / 2)}`); });
	} else if (cmd === 'value') {
		walk(win, (el, e) => { if (e.AXRole === role && named(e, n)) { if (e.AXValue !== undefined) lines.push(text(e)); return true; } });
	} else if (cmd === 'label') {
		walk(win, (el, e) => { if (e.AXRole === role && named(e, n)) { lines.push(name(e)); return true; } });
	} else if (cmd === 'enabled') {
		walk(win, (el, e) => {
			if (e.AXRole !== role || !named(e, n)) return false;
			const v = Ref();
			if ($.AXUIElementCopyAttributeValue(el, $('AXEnabled'), v) === 0) lines.push(String(ObjC.castRefToObject(v[0]).js));
			return true;
		});
	} else if (cmd === 'badge') {
		walk(win, (el, e) => { if (e.AXRole === role && named(e, n)) { if (e.AXValueDescription) lines.push(e.AXValueDescription); return true; } });
	} else if (cmd === 'rect') {
		walk(win, (el, e) => { if (is(e, role, n)) { lines.push([...e.AXPosition, ...e.AXSize].join(' ')); return true; } });
	} else if (cmd === 'rows') {
		const rows = [];
		walk(win, (el, e) => { if (name(e) === 'code line' && e.AXValue !== undefined) rows.push([e.AXPosition[1], text(e)]); });
		rows.sort((a, b) => a[0] - b[0]).forEach((r) => lines.push(r[1]));
	} else if (cmd === 'selected') {
		const rows = [];
		walk(win, (el, e) => {
			const m = (e.AXIdentifier || '').match(/^files\.(?:file|folder)\.(.*)$/);
			if (m && e.AXValue === 'selected') rows.push([e.AXPosition[1], m[1]]);
		});
		rows.sort((a, b) => a[0] - b[0]).forEach((r) => lines.push(r[1]));
	} else if (cmd === 'press') {
		let r = 'not found';
		walk(win, (el, e) => {
			if (e.AXRole !== role || !named(e, n)) return false;
			const code = $.AXUIElementPerformAction(el, $('AXPress'));
			r = code === 0 ? 'pressed' : `press failed: ${code}`;
			return true;
		});
		return r;
	}
	return lines.join('\n');
}
