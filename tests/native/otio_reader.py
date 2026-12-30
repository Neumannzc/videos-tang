"""Optional cross-check using the Academy's opentimelineio Python adapter."""
import opentimelineio as otio
import sys,json
from pathlib import Path

def read(file):
    timeline=otio.adapters.read_from_file(str(file))
    assert timeline.duration()==otio.opentime.RationalTime(130,25),timeline.duration()
    assert len(timeline.video_tracks())==len(timeline.audio_tracks())==2
    positions=[]
    for track in timeline.tracks:
        assert track.duration().to_frames()==130
        cells=[]
        for c in track.find_clips():
            target=Path(c.media_reference.target_url)
            if not target.is_absolute():target=file.parent/target
            assert target.is_file(),target
            cells.append([c.range_in_parent().start_time.to_frames(),c.source_range.start_time.to_frames(),c.duration().to_frames()])
        positions.append(cells)
    assert positions==[[[0,10,50],[60,30,70]],[[20,65,30]],[[0,10,50],[60,30,70]],[[50,20,30]]],positions
    markers={m.name:m.marked_range.start_time.to_frames() for m in timeline.tracks.markers}
    assert markers=={'开头':20,'回到海边':90}
    print(json.dumps(dict(reader='OpenTimelineIO '+otio.__version__,rate=25,frames=130,positions=positions,markers=markers,mediaRelinked=True),ensure_ascii=False))

if __name__=='__main__':read(Path(sys.argv[1]))
