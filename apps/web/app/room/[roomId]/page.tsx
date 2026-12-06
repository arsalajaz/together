import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { RoomScreen } from "@/components/room/room-screen";

export const metadata: Metadata = {
  title: "Room",
  robots: { index: false, follow: false },
};

export default async function RoomPage({ params }: { params: Promise<{ roomId: string }> }) {
  const { roomId } = await params;
  if (!/^[A-Za-z0-9_-]{22}$/.test(roomId)) notFound();
  return <RoomScreen roomId={roomId} />;
}
