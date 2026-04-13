import { memo } from "react";

type Props = {
  output: string;
};

function Output({ output }: Props) {
  return (
    <div
      style={{
        height: "150px",
        background: "black",
        color: "lime",
        padding: "10px",
        overflow: "auto",
        whiteSpace: "pre-wrap",
      }}
    >
      {output}
    </div>
  );
}

export default memo(Output);
