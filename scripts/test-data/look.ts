// Look at the test app's page, or do something in it, without the mouse and
// without its window in front. The test app must have been started with
// `scripts/start-test-app.ps1 -Port <port>`.
//
//   bun scripts/test-data/look.ts --port 9333 --page Fights --size 1180x700 \
//     --eval "document.title" --shot data/test/shots/fights.png
//
// `--page` presses that button of the header; `--eval` runs JavaScript in the
// page and prints the result. `--size` is the page's size in pixels; without
// it, the window's own. A picture of the copy shows real data: keep it in
// `data/test`.

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { option, run } from "./folders";

interface Answer {
  id?: number;
  result?: Record<string, unknown>;
  error?: { message: string };
}

async function connect(port: string) {
  const pages = (await fetch(`http://127.0.0.1:${port}/json`)
    .then((response) => response.json())
    .catch(() => {
      throw new Error(`Nothing answers on port ${port}. Start the test app with -Port ${port}.`);
    })) as { type: string; url: string; webSocketDebuggerUrl: string }[];
  const page = pages.find((one) => one.type === "page" && one.url.includes("tauri.localhost"));
  if (!page) throw new Error(`The program on port ${port} is not the test app.`);
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((done, failed) => {
    socket.onopen = done;
    socket.onerror = () => failed(new Error("The test app closed the connection."));
  });
  let last = 0;
  const waiting = new Map<number, (answer: Answer) => void>();
  socket.onmessage = ({ data }) => {
    const answer = JSON.parse(String(data)) as Answer;
    if (answer.id) waiting.get(answer.id)?.(answer);
  };
  const send = async (method: string, params: object = {}) => {
    const id = ++last;
    const answer = await new Promise<Answer>((done) => {
      waiting.set(id, done);
      socket.send(JSON.stringify({ id, method, params }));
    });
    if (answer.error) throw new Error(`${method}: ${answer.error.message}`);
    return answer.result ?? {};
  };
  return { send, close: () => socket.close() };
}

await run(async () => {
  const { send, close } = await connect(option("port") ?? "9333");
  const evaluate = async (expression: string) => {
    const { result, exceptionDetails } = (await send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    })) as {
      result: { value?: unknown };
      exceptionDetails?: { exception?: { description?: string } };
    };
    if (exceptionDetails) {
      throw new Error(exceptionDetails.exception?.description ?? "The page threw an error.");
    }
    return result.value;
  };

  const asked = option("size");
  const size = asked?.match(/^(\d+)x(\d+)$/);
  if (asked && !size) throw new Error("--size takes a width and a height, like 1180x700");
  if (size) {
    await send("Emulation.setDeviceMetricsOverride", {
      width: Number(size[1]),
      height: Number(size[2]),
      deviceScaleFactor: 1,
      mobile: false,
    });
  }
  const page = option("page");
  if (page) {
    const press = `(() => {
        const button = [...document.querySelectorAll("header button, nav button, header a")]
          .find((one) => one.textContent.trim() === ${JSON.stringify(page)});
        button?.click();
        return Boolean(button);
      })()`;
    // The page may still be loading.
    let found = await evaluate(press);
    for (let tries = 0; !found && tries < 40; tries++) {
      await Bun.sleep(250);
      found = await evaluate(press).catch(() => false);
    }
    if (!found) throw new Error(`The header has no "${page}".`);
  }
  await Bun.sleep(700);
  const expression = option("eval");
  if (expression) console.log(JSON.stringify(await evaluate(expression), null, 2));
  const shot = option("shot");
  if (shot) {
    const { data } = await send("Page.captureScreenshot", { format: "png" });
    mkdirSync(dirname(resolve(shot)), { recursive: true });
    writeFileSync(shot, Buffer.from(String(data), "base64"));
    console.log(resolve(shot));
  }
  close();
});
