import { appendFileSync } from 'fs';

const getSession = async () => {
    const res = await fetch("https://dr.miromind.ai/api/config", {
        headers: {
            accept: "application/json",
            "cache-control": "no-cache"
        },
        method: "GET"
    });

    // Try Set-Cookie header(s)
    const sc = res.headers.get("set-cookie") || res.headers.get("Set-Cookie");
    const cookies = {};
    if (sc) {
        // split on commas that are followed by another cookie name (avoid splitting commas inside values)
        const parts = sc.split(/,(?=\s*[^=;]+=[^;]+)/);
        for (const part of parts) {
            const [pair] = part.split(";");
            const idx = pair.indexOf("=");
            if (idx > -1) {
                const name = pair.slice(0, idx).trim();
                const value = pair.slice(idx + 1).trim();
                cookies[name] = value;
            }
        }
        return cookies;
    }

    // Fallback: try JSON body (some APIs return cookie info in JSON)
    try {
        const json = await res.json();
        const raw = json?.cookie ?? json?.cookies;
        if (raw) {
            if (typeof raw === "object" && !Array.isArray(raw)) return raw;
            const arr = Array.isArray(raw) ? raw : String(raw).split(/;\s*/);
            for (const item of arr) {
                const [pair] = String(item).split(";");
                const idx = pair.indexOf("=");
                if (idx > -1) {
                    const name = pair.slice(0, idx).trim();
                    const value = pair.slice(idx + 1).trim();
                    cookies[name] = value;
                }
            }
            return cookies;
        }
    } catch (e) {
        // ignore parse errors
    }

    return cookies;
};

const main = async () => {
    const cookies = await getSession();
    console.log("Cookies:", cookies);
    const res = await fetch("https://dr.miromind.ai/api/chat/stream", {
        "headers": {
            "accept": "*/*",
            "accept-language": "zh-CN,zh;q=0.9",
            "authorization": "",
            "cache-control": "no-cache",
            "content-type": "application/json",
            "pragma": "no-cache",
            "sec-ch-ua": "\"Not(A:Brand\";v=\"8\", \"Chromium\";v=\"144\", \"Microsoft Edge\";v=\"144\"",
            "sec-ch-ua-mobile": "?0",
            "sec-ch-ua-platform": "\"Windows\"",
            "sec-fetch-dest": "empty",
            "sec-fetch-mode": "cors",
            "sec-fetch-site": "same-origin",
            "cookie": Object.entries(cookies).map(([k, v]) => `${k}=${v}`).join("; "),
            "Referer": "https://dr.miromind.ai/"
        },
        "body": "{\"messages\":[{\"role\":\"user\",\"content\":\"查一下SVCFusion\"}],\"debug\":false}",
        "method": "POST"
    });
    const header = res.headers
    console.log(header);
    const reader = res.body.getReader();
    while (true) {
        const decoder = new TextDecoder();
        let buffer = "";

        const emitEvent = (raw) => {
            const ev = { id: null, event: "message", data: null };
            const dataLines = [];
            for (const line of raw.split(/\r?\n/)) {
                if (!line) continue;
                const idx = line.indexOf(":");
                if (idx === -1) continue;
                const field = line.slice(0, idx).trim();
                const value = line.slice(idx + 1).trim();
                if (field === "event") ev.event = value || "message";
                else if (field === "id") ev.id = value;
                else if (field === "data") dataLines.push(value);
                else if (field === "retry") ev.retry = Number(value) || ev.retry;
            }
            const dataText = dataLines.join("\n");
            try {
                ev.data = dataText ? JSON.parse(dataText) : null;
            } catch {
                ev.data = dataText;
            }
            console.log("SSE event:", ev);
            appendFileSync('a.txt', JSON.stringify(ev) + '\n');

            return ev;
        };

        while (true) {
            const { done, value } = await reader.read();
            if (done) break;
            buffer += decoder.decode(value, { stream: true });

            // Extract complete events separated by a blank line
            let sepIndex;
            while ((sepIndex = buffer.indexOf("\n\n")) !== -1 || (sepIndex = buffer.indexOf("\r\n\r\n")) !== -1) {
                const rawEvent = buffer.slice(0, sepIndex);
                buffer = buffer.slice(sepIndex + (buffer[sepIndex] === "\r" ? 4 : 2));
                emitEvent(rawEvent);
            }
        }

        // flush any remaining buffered event
        if (buffer.trim()) {
            emitEvent(buffer.trim());
        }
    }
}

main();