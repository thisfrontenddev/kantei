// A small reader of Bash and PowerShell commands: enough to tell which
// programs a command starts and with which words. It is not a full shell.

// Marks a `$` that the shell would not expand (single quotes, escapes).
const LITERAL_DOLLAR = "\uE000";

/**
 * Split a command into its parts, in order. A part is a simple command
 * `{ words, redirects, writes, heredoc, piped }`, or a `{ scope }`: "open" and
 * "close" around a Bash subshell, "{" and "}" around a block.
 */
export function split(command, powershell) {
  return read(command, powershell, 0, false).parts;
}

/** Read from `start`; a substitution ends at the bracket that closes it. */
function read(command, powershell, start, inside) {
  const parts = [];
  let brackets = 0;
  const escaping = powershell ? "`" : "\\";
  let part = { words: [], redirects: [], writes: [], heredoc: "", piped: false };
  let word = null;
  let toRedirect = "";
  let heredocs = [];

  const endWord = () => {
    if (word !== null) {
      if (toRedirect) part.redirects.push(word);
      else part.words.push(word);
      if (toRedirect === ">") part.writes.push(word);
      toRedirect = "";
    }
    word = null;
  };
  const endPart = (piped = false) => {
    endWord();
    toRedirect = "";
    if (part.words.length > 0 || part.redirects.length > 0) parts.push(part);
    part = { words: [], redirects: [], writes: [], heredoc: "", piped };
  };
  const add = (text) => {
    word = (word ?? "") + text;
  };
  const literal = (text) => add(text.replaceAll("$", LITERAL_DOLLAR));
  // What stands in $( ) runs first, on its own.
  const substitute = (from) => {
    const inner = read(command, powershell, from, true);
    parts.push({ scope: "open" }, ...inner.parts, { scope: "close" });
    add(`${LITERAL_DOLLAR}()`);
    return inner.end;
  };

  let i = start;
  while (i < command.length) {
    const c = command[i];
    const rest = command.slice(i, i + 3);
    if (powershell && /^@['"]\r?\n/.test(command.slice(i, i + 4))) {
      const close = command.indexOf(`\n${command[i + 1]}@`, i);
      const end = close < 0 ? command.length : close;
      const text = command.slice(command.indexOf("\n", i) + 1, end);
      if (command[i + 1] === "'") literal(text);
      else add(text);
      i = end + 3;
    } else if (c === escaping) {
      const next = command[i + 1] ?? "";
      if (next === "\n") i += 2;
      else if (command.startsWith("\r\n", i + 1)) i += 3;
      else {
        literal(next);
        i += 2;
      }
    } else if (c === "'") {
      let end = command.indexOf("'", i + 1);
      while (powershell && end >= 0 && command[end + 1] === "'") {
        end = command.indexOf("'", end + 2);
      }
      if (end < 0) end = command.length;
      literal(command.slice(i + 1, end));
      i = end + 1;
    } else if (c === '"') {
      add("");
      i++;
      while (i < command.length && command[i] !== '"') {
        if (command[i] === escaping && (powershell || /["\\$`]/.test(command[i + 1] ?? ""))) {
          literal(command[i + 1] ?? "");
          i += 2;
        } else if (command.startsWith("$(", i)) i = substitute(i + 2);
        else add(command[i++]);
      }
      i++;
    } else if (rest.startsWith("$(")) {
      i = substitute(i + 2);
    } else if (rest.startsWith("${")) {
      const end = command.indexOf("}", i);
      add(command.slice(i, end < 0 ? command.length : end + 1));
      i = end < 0 ? command.length : end + 1;
    } else if (c === "`") {
      // Bash's old form of $( ).
      const end = command.indexOf("`", i + 1);
      const stop = end < 0 ? command.length : end;
      parts.push({ scope: "open" }, ...split(command.slice(i + 1, stop), powershell));
      parts.push({ scope: "close" });
      add(`${LITERAL_DOLLAR}()`);
      i = stop + 1;
    } else if (powershell && rest.startsWith("<#")) {
      const end = command.indexOf("#>", i);
      i = end < 0 ? command.length : end + 2;
    } else if (c === "#" && word === null) {
      const end = command.indexOf("\n", i);
      i = end < 0 ? command.length : end;
    } else if (c === "\n") {
      const owner = part;
      endPart();
      i++;
      for (const { mark, tabs } of heredocs) {
        while (i < command.length) {
          let end = command.indexOf("\n", i);
          if (end < 0) end = command.length;
          const line = command.slice(i, end).replace(/\r$/, "");
          i = end + 1;
          if ((tabs ? line.trimStart() : line) === mark) break;
          owner.heredoc += `${line}\n`;
        }
      }
      heredocs = [];
    } else if (/\s/.test(c)) {
      endWord();
      i++;
    } else if (!powershell && rest.startsWith("<<") && rest !== "<<<") {
      const opening = /^<<(-?)\s*(['"\\]?)([\w.-]+)\2?/.exec(command.slice(i));
      endWord();
      if (opening) heredocs.push({ mark: opening[3], tabs: opening[1] === "-" });
      i += opening ? opening[0].length : 2;
    } else if (c === ">" || c === "<") {
      if (word !== null && /^\d$|^&$/.test(word)) word = null;
      endWord();
      while (/[<>|]/.test(command[i] ?? "")) i++;
      if (command[i] === "&") {
        i++;
        while (/[\d-]/.test(command[i] ?? "")) i++;
      } else toRedirect = c;
    } else if (c === "&" && command[i + 1] === ">") {
      i++;
    } else if (c === ";" || c === "&" || c === "|") {
      const pipe = c === "|" && command[i + 1] !== "|";
      endPart(pipe);
      while (/[;&|]/.test(command[i] ?? "")) i++;
    } else if (c === "(" || c === ")") {
      if (inside && c === ")" && brackets === 0) break;
      brackets += c === "(" ? 1 : -1;
      endPart();
      if (!powershell) parts.push({ scope: c === "(" ? "open" : "close" });
      i++;
    } else if ((c === "{" || c === "}") && (powershell || word === null)) {
      if (!powershell && c === "{" && !/\s/.test(command[i + 1] ?? " ")) add(c);
      else {
        endPart();
        parts.push({ scope: c });
      }
      i++;
    } else {
      add(c);
      i++;
    }
  }
  endPart();
  return { parts, end: Math.min(i + 1, command.length) };
}

/** Fill in the variables a word names; one that is not known stays as it is. */
export function expand(word, lookup) {
  return word
    .replace(/\$\{(?:env:)?(\w+)\}|\$(?:env:)?(\w+)/gi, (all, a, b) => lookup(a ?? b) ?? all)
    .replaceAll(LITERAL_DOLLAR, "$");
}
