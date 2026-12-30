import type { NextApiRequest, NextApiResponse } from "next";

type Data = { title: string } | { error: string };

export default function handler(req: NextApiRequest, res: NextApiResponse<Data>) {
  if (req.method !== "POST") {
    res.setHeader("Allow", "POST");
    return res.status(405).json({ error: "POST only" });
  }
  res.status(201).json({ title: req.body.title });
}
