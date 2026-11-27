# git filter-repo --file-info-callback body for the lane-coreutils mirror.
#
# For a few commits before it was published, the coreutils project carried
# an Apache-2.0 LICENSE and a README claiming independent reimplementation;
# the collection is licensed GPL-3.0-or-later as a derivative of GNU
# coreutils (LN-756). This callback rewrites those historical versions to
# the GPL LICENSE and the current provenance and licence paragraphs, so the
# public history never shows the Apache licence. It is deterministic, so
# later runs of publish.sh give the same mirror commits and push as a
# fast-forward. LANE_MONOREPO must name the monorepo's root.
import os
import re

if "gpl" not in value.data:
    root = os.environ["LANE_MONOREPO"]
    with open(os.path.join(root, "projects", "coreutils", "LICENSE"), "rb") as f:
        value.data["gpl"] = f.read()
    with open(os.path.join(root, "projects", "coreutils", "README.md"), "rb") as f:
        readme = f.read()
    value.data["prov"] = re.search(
        rb"\*\*Provenance and licence\.\*\*.*?compiler's licence\.", readme, re.S
    ).group(0)
    value.data["lic"] = re.search(
        rb"Licensed under the \[GNU General Public License.*?licensed GPL-3\.0-or-later\.",
        readme,
        re.S,
    ).group(0)

base = os.path.basename(filename)
if base in (b"LICENSE", b"README.md") and b"/" not in filename.replace(b"projects/coreutils/", b""):
    data = value.get_contents_by_identifier(blob_id)
    new = data
    if base == b"LICENSE" and b"Apache License" in data:
        new = value.data["gpl"]
    if base == b"README.md":
        new = re.sub(
            rb"\*\*Independent reimplementations\.\*\*.*?not code taken from it\.",
            lambda m: value.data["prov"],
            new,
            flags=re.S,
        )
        new = new.replace(
            b"Licensed under the [Apache License, Version 2.0](LICENSE).", value.data["lic"]
        )
    if new != data:
        blob_id = value.insert_file_with_contents(new)
return (filename, mode, blob_id)
