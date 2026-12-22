import type { FlamewakeTell } from "../../../shared/flamewake";

export class History {
  readonly latest = new Map<string, FlamewakeTell>();
  readonly talk: FlamewakeTell[] = [];

  remember(tell: FlamewakeTell) {
    switch (tell.type) {
      case "hello":
      case "state":
      case "notes":
      case "spent":
        this.latest.set(tell.type, tell);
        break;
      case "check":
        this.latest.set(tell.what, tell);
        break;
      case "fuse":
        if (tell.left > 0) this.latest.set("fuse", tell);
        else this.latest.delete("fuse");
        break;
      case "act":
      case "said":
      case "answer": {
        if (tell.type === "act") {
          const index = this.talk.findIndex(
            (row) => row.type === "act" && row.said === tell.said && row.id === tell.id,
          );
          if (index >= 0) {
            this.talk[index] = tell;
            break;
          }
        }
        this.talk.push(tell);
        if (this.talk.length > 300) this.talk.shift();
        break;
      }
    }
  }

  list() {
    return [...this.latest.values(), ...this.talk];
  }
}
