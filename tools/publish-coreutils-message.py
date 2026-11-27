# git filter-repo --message-callback body for the lane-coreutils mirror:
# the commit that added each project's licence described the coreutils one
# as Apache-2.0 and "independent reimplementations"; in this mirror the
# message matches the GPL history the file-info callback produces (LN-756).
message = message.replace(b"so each gets the Apache-2.0 LICENSE", b"so each gets its LICENSE")
return message.replace(
    b"the coreutils README says the tools are independent reimplementations",
    b"the coreutils README states its provenance and its GPL-3.0-or-later licence",
)
