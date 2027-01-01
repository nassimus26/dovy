# Geospatial data

`dovydb_geo` (`products/db/geo`) keeps places and geometries, in Dovy and in SQL. In SQL it has PostGIS's types, functions and spatial index, for the part of PostGIS most applications use; [what is left out](#what-is-not-there) is listed below.

## In SQL

A session or server given the extension `Gis()` has the types `geometry` and `geography`; the `dovy-db` server has it already, and answers `create extension if not exists postgis`.

```sql
create table places (
  id int primary key, name text,
  at geography(Point, 4326),
  zone geometry(Polygon, 4326));
create index places_at on places using gist (at);
create index places_zone on places using gist (zone);

insert into places values (1, 'Louvre', 'POINT(2.3376 48.8606)',
  ST_MakeEnvelope(2.33, 48.858, 2.342, 48.863, 4326));

-- within 5 km, nearest first
select name, ST_Distance(at, 'POINT(2.3522 48.8566)'::geography) as meters
from places
where ST_DWithin(at, 'POINT(2.3522 48.8566)'::geography, 5000)
order by meters;

-- the zones a point is in
select name from places
where ST_Contains(zone, ST_SetSRID(ST_MakePoint(2.3376, 48.8606), 4326));
```

| Type | Measures |
|---|---|
| `geometry`, `geometry(Polygon, 4326)` | On a plane, in the units of its reference system: degrees for 4326, metres for 3857, UTM and Lambert-93 |
| `geography`, `geography(Point, 4326)` | Longitude and latitude, in metres on the Earth |

A column with a type or SRID refuses another (`22023`). Both types take WKT, EWKT (`SRID=4326;POINT(2 48)`), WKB and EWKB in hexadecimal, and GeoJSON, and are read as hexadecimal EWKB, which is what PostGIS sends and its client libraries read; the wire protocol describes them as `text`.

**`geography` measures on a sphere**, of radius 6,371,008.8 m, and not on the WGS 84 spheroid. Distances are up to about 0.5% off PostGIS's default ones, and equal to those it gives with `use_spheroid` false; that argument is accepted and changes nothing.

### Functions

| Group | Functions |
|---|---|
| From text and bytes | `ST_GeomFromText`, `ST_GeometryFromText`, `ST_GeomFromEWKT`, `ST_WKTToSQL`, `ST_PointFromText`, `ST_LineFromText`, `ST_PolygonFromText`, `ST_GeogFromText`, `ST_GeographyFromText`, `ST_GeomFromWKB`, `ST_GeomFromEWKB`, `ST_GeomFromGeoJSON` |
| Built | `ST_MakePoint`, `ST_Point`, `ST_MakeLine`, `ST_MakePolygon`, `ST_MakeEnvelope`, `ST_Collect` |
| To text and bytes | `ST_AsText`, `ST_AsEWKT`, `ST_AsGeoJSON`, `ST_AsBinary`, `ST_AsEWKB`, `ST_AsHEXEWKB` |
| What it is | `ST_X`, `ST_Y`, `ST_XMin`, `ST_YMin`, `ST_XMax`, `ST_YMax`, `ST_SRID`, `ST_GeometryType`, `GeometryType`, `ST_Dimension`, `ST_NPoints`, `ST_NumPoints`, `ST_PointN`, `ST_StartPoint`, `ST_EndPoint`, `ST_NumGeometries`, `ST_GeometryN`, `ST_ExteriorRing`, `ST_NumInteriorRings`, `ST_InteriorRingN`, `ST_IsEmpty`, `ST_IsClosed` |
| Measures | `ST_Distance`, `<->`, `ST_DWithin`, `ST_Area`, `ST_Length`, `ST_Perimeter` (both types), `ST_DistanceSphere` |
| Relations | `ST_Intersects`, `ST_Covers`, `ST_CoveredBy` (both types), `ST_Disjoint`, `ST_Contains`, `ST_ContainsProperly`, `ST_Within`, `ST_Touches`, `ST_Crosses`, `ST_Overlaps`, `ST_Equals`, `ST_Relate`, `&&` |
| Made from others | `ST_Transform`, `ST_SetSRID`, `ST_Centroid`, `ST_Envelope`, `ST_ConvexHull`, `ST_Buffer`, `ST_Simplify`, `ST_Multi`, `ST_FlipCoordinates`, `ST_Translate` |
| Over a group | `ST_Collect`, `ST_Extent` |

Relations are computed from the DE-9IM matrix with orientations that rounding cannot turn, so a point on an edge is on it.

`ST_Buffer` makes the buffer of a point, a straight line of two points or a convex polygon, for a distance of 0 or more, with 8 segments a quarter circle unless told; for anything else it fails with `0A000` rather than give a wrong shape.

### Reference systems

`ST_Transform` knows WGS 84 longitude and latitude (4326; 4258 and 4269 are taken as the same), Web Mercator (3857), the 120 UTM zones (32601 to 32660 and 32701 to 32760) and Lambert-93 (2154). A program adds others with `addSystem(srid, toDegrees, fromDegrees)`. There is no datum shift: a system on another datum has to do its own.

### The spatial index

`create index ... using gist (column)` answers `&&`, `ST_DWithin` and every relation above but `ST_Disjoint` and `ST_Relate`; the exact condition is then checked on the rows found. `order by at <-> point limit k` gives the right rows but scans: add an `ST_DWithin` to use the index.

Each geometry's box is one key, under the size of the box and its corner's place on a Z-order curve, so rows written by different transactions never touch the same key. `with (extent = n)` says how far coordinates go from 0 when they are not degrees (33,554,432 by default); what is farther is still found, only more slowly.

## In Dovy

```kotlin dovy
let zone = parseGeometry("SRID=4326;POLYGON((2 48,3 48,3 49,2 49,2 48))")?
let here = Geometry.Point([Position(2.35, 48.85)])
let inside = relation(zone.shape, here).matches("T*****FF*")
let flat = transformed(zone, 32631)?
let hectares = planarArea(flat.shape) / 10000.0
let text = toGeoJson(zone.shape)
```

`Geometry` has the seven kinds: points, lines, polygons with holes, their multiples, and collections. `toWkt`, `toWkb`, `toEwkb`, `toGeoJson` and `parseWkt`, `parseWkb`, `parseGeoJson`, `parseGeometry` read and write them; `planarDistance`, `geodeticDistance`, `intersects`, `relation`, `centroid`, `convexHull`, `buffered` and `simplified` compute on them.

Two indexes are used without SQL tables:

- **Places**: `createGeoIndex` keeps points (`GeoPoint(lat, lng)`) under Z-order cell ids: `within(t, center, meters)`, `inBox`, `inPolygon`, `nearest(t, center, k)`, and `live(db, region)`, a geofence. In SQL, `geo_within` and `geo_nearest` read it.
- **Shapes**: `createShapeIndex` is an R-tree of points, lines, polygons and boxes: `intersecting(t, shape)`, `within(t, area)`, `containing(t, point)`. In SQL, `shapes_containing` and `shapes_in_box`. Every insert rewrites the tree's root, so concurrent writers wait for each other or conflict: prefer a `gist` index for data many clients write.

## Checked against PostGIS

PostGIS 3.4.3 was asked the same 5,910 questions: DE-9IM matrices, ten relations and distances of 900 random pairs, formats, measures, centroids, hulls, simplification, transforms to and from Web Mercator, UTM and Lambert-93, and measures on the sphere. Every answer is the same, numbers to within 1 in 10 million, except the area of 60 `geography` triangles on the sphere: there PostGIS is up to 0.7% away from the area the triangle's angles give (Girard's theorem), and Dovy-DB within 5 in a billion. The questions and how to ask them again are in [products/db/compare](../compare/README.md).

## What is not there

- Heights and measures (Z, M): a geometry that has them is refused with `0A000`, not cut to two dimensions.
- `ST_Union`, `ST_Intersection`, `ST_Difference`, `ST_SymDifference`, and buffers other than those above.
- `ST_IsValid`, `ST_MakeValid`: a polygon that crosses itself is accepted, and relations with it mean nothing.
- Measures on the spheroid, datum shifts, and the `spatial_ref_sys` table.
- Relations other than `ST_Intersects` and `ST_Disjoint` with a `GEOMETRYCOLLECTION`, which fail with `XX000`.
- Nearest neighbours read from the index, curves, triangulated surfaces, topology, rasters, vector tiles, geocoding, clustering functions.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
