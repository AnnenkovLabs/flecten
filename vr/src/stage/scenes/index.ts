/** Literal test content, as an author would write it. */
import after from "./after.png";
import before from "./before.png";

export const MATERIALS = { pictures: { before, after } };

const change =
  "const reply = await bank.confirm(order);\nconst reply = await within(300, bank.confirm(order));\nif (!reply) return payLater(order);";
const query = "UPDATE tickets\nSET left = left - 1\nWHERE event = $1 AND left > 0;";

const payment = (s: string[]) => `
await step(${JSON.stringify(s[0])},
  code(${JSON.stringify(s[1])}, { language: "text", highlight: [2] }));
await step(${JSON.stringify(s[2])});
await step(${JSON.stringify(s[3])},
  code(${JSON.stringify(change)}, { removed: [1], added: [2, 3] }));
`;

const page = (s: string[]) => `
await step(${JSON.stringify(s[0])}, picture("before"));
await step(${JSON.stringify(s[1])}, picture("after"));
`;

const ticket = (s: string[]) => `
await step(${JSON.stringify(s[0])});
await step(${JSON.stringify(s[1])});
await step(${JSON.stringify(s[2])});
const sheet = code(${JSON.stringify(query)}, { language: "sql", highlight: [3] });
await step(${JSON.stringify(s[3])}, sheet);
sheet.lift(3);
`;

const answer = (s: string[]) => `await say(${JSON.stringify(s[0])});`;

export const SCENES: Record<string, string> = {
  "payment-en": payment([
    "Payment is slow because the bank answers in 1.9 seconds.",
    "POST /pay          2.0 s\n  bank.confirm     1.9 s\n  everything else  0.1 s",
    "Everything else takes 0.1 seconds.",
    "I added a timeout: after 0.3 seconds we continue without waiting.",
  ]),
  "payment-ru": payment([
    "Оплата тормозит, потому что банк отвечает 1,9 секунды.",
    "POST /pay         2.0 s\n  bank.confirm    1.9 s\n  всё остальное   0.1 s",
    "Всё остальное занимает 0,1 секунды.",
    "Я поставил ограничение: через 0,3 секунды идём дальше, не дожидаясь банка.",
  ]),
  "page-en": page([
    "Before: the cookie banner covered the Pay button, so nobody could press it.",
    "Now the banner sits at the bottom, and the Pay button can be pressed.",
  ]),
  "page-ru": page([
    "Было: окно про cookies закрывало кнопку Pay, и её нельзя было нажать.",
    "Стало: окно теперь внизу, и кнопку Pay можно нажать.",
  ]),
  "ticket-en": ticket([
    "Anya opens the page and sees 1 ticket.",
    "Boris opens the page and also sees 1 ticket.",
    "Both press Buy. 2 tickets are sold, but there was only 1.",
    "Now the database sells a ticket only while one is left.",
  ]),
  "ticket-ru": ticket([
    "Аня открывает страницу и видит 1 билет.",
    "Боря открывает страницу и тоже видит 1 билет.",
    "Оба нажимают «Купить». Продано 2 билета, а был только 1.",
    "Теперь база продаёт билет, только пока он остался.",
  ]),
  "answer-en": answer(["No, I did not change the tests. All 214 of them pass."]),
  "answer-ru": answer(["Нет, тесты я не менял. Все 214 проходят."]),
};
