type Props = {
  output: string;
};

export default function Output({ output }: Props) {
  return (
    <div
      style={{
        height: "150px",
        background: "black",
        color: "lime",
        padding: "10px",
        overflow: "auto",
      }}
    >
      {output}
    </div>
  );
}