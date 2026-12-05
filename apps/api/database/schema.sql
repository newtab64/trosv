
CREATE TABLE public.amenities (
    id bigint NOT NULL,
    name character varying(100) NOT NULL
);

CREATE SEQUENCE public.amenities_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.amenities_id_seq OWNED BY public.amenities.id;

CREATE TABLE public.amenity_listing (
    listing_id bigint NOT NULL,
    amenity_id bigint NOT NULL
);

CREATE TABLE public.cities (
    id bigint NOT NULL,
    name character varying(150) NOT NULL,
    type character varying(20) NOT NULL,
    latitude numeric(10,7),
    longitude numeric(10,7)
);

CREATE SEQUENCE public.cities_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.cities_id_seq OWNED BY public.cities.id;

CREATE TABLE public.conversations (
    id bigint NOT NULL,
    listing_id bigint,
    student_id bigint NOT NULL,
    landlord_id bigint NOT NULL,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);

CREATE SEQUENCE public.conversations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.conversations_id_seq OWNED BY public.conversations.id;

CREATE TABLE public.favorites (
    user_id bigint NOT NULL,
    listing_id bigint NOT NULL,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);

CREATE TABLE public.listing_images (
    id bigint NOT NULL,
    listing_id bigint NOT NULL,
    path character varying(500) NOT NULL
);

CREATE SEQUENCE public.listing_images_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.listing_images_id_seq OWNED BY public.listing_images.id;

CREATE TABLE public.listings (
    id bigint NOT NULL,
    user_id bigint NOT NULL,
    ward_id bigint NOT NULL,
    title character varying(200) NOT NULL,
    description text,
    type character varying(20) NOT NULL,
    price integer NOT NULL,
    area_m2 numeric(6,1) NOT NULL,
    address character varying(300) NOT NULL,
    latitude numeric(10,7) NOT NULL,
    longitude numeric(10,7) NOT NULL,
    status character varying(20) DEFAULT 'available'::character varying NOT NULL,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);

CREATE SEQUENCE public.listings_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.listings_id_seq OWNED BY public.listings.id;

CREATE TABLE public.messages (
    id bigint NOT NULL,
    conversation_id bigint NOT NULL,
    sender_id bigint NOT NULL,
    body text NOT NULL,
    attachment_path character varying(500),
    attachment_name character varying(255),
    read_at timestamp(0) without time zone,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone,
    deleted_at timestamp(0) without time zone,
    deleted_for_user_ids jsonb,
    seen_at timestamp(0) without time zone,
    reactions jsonb
);

CREATE SEQUENCE public.messages_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.messages_id_seq OWNED BY public.messages.id;

CREATE TABLE public.reviews (
    id bigint NOT NULL,
    listing_id bigint NOT NULL,
    student_id bigint NOT NULL,
    listing_rating smallint NOT NULL,
    landlord_rating smallint NOT NULL,
    comment text,
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone
);

CREATE SEQUENCE public.reviews_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.reviews_id_seq OWNED BY public.reviews.id;

CREATE TABLE public.schools (
    id bigint NOT NULL,
    name character varying(200) NOT NULL,
    latitude numeric(10,7) NOT NULL,
    longitude numeric(10,7) NOT NULL,
    city_id bigint,
    ward_id bigint
);

CREATE SEQUENCE public.schools_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.schools_id_seq OWNED BY public.schools.id;

CREATE TABLE public.users (
    id bigint NOT NULL,
    name character varying(100) NOT NULL,
    email character varying(255) NOT NULL,
    password character varying(255) NOT NULL,
    role character varying(20) NOT NULL,
    phone character varying(20),
    bio text,
    school_id bigint,
    budget_min integer,
    budget_max integer,
    sleep_schedule character varying(10),
    cleanliness smallint,
    smoking boolean,
    personality character varying(15),
    interests character varying(255),
    looking_for_roommate boolean DEFAULT false NOT NULL,
    remember_token character varying(100),
    created_at timestamp(0) without time zone,
    updated_at timestamp(0) without time zone,
    avatar character varying(20)
);

CREATE SEQUENCE public.users_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.users_id_seq OWNED BY public.users.id;

CREATE TABLE public.wards (
    id bigint NOT NULL,
    name character varying(200) NOT NULL,
    latitude numeric(10,7) NOT NULL,
    longitude numeric(10,7) NOT NULL,
    city_id bigint
);

CREATE SEQUENCE public.wards_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.wards_id_seq OWNED BY public.wards.id;

ALTER TABLE ONLY public.amenities ALTER COLUMN id SET DEFAULT nextval('public.amenities_id_seq'::regclass);

ALTER TABLE ONLY public.cities ALTER COLUMN id SET DEFAULT nextval('public.cities_id_seq'::regclass);

ALTER TABLE ONLY public.conversations ALTER COLUMN id SET DEFAULT nextval('public.conversations_id_seq'::regclass);

ALTER TABLE ONLY public.listing_images ALTER COLUMN id SET DEFAULT nextval('public.listing_images_id_seq'::regclass);

ALTER TABLE ONLY public.listings ALTER COLUMN id SET DEFAULT nextval('public.listings_id_seq'::regclass);

ALTER TABLE ONLY public.messages ALTER COLUMN id SET DEFAULT nextval('public.messages_id_seq'::regclass);

ALTER TABLE ONLY public.reviews ALTER COLUMN id SET DEFAULT nextval('public.reviews_id_seq'::regclass);

ALTER TABLE ONLY public.schools ALTER COLUMN id SET DEFAULT nextval('public.schools_id_seq'::regclass);

ALTER TABLE ONLY public.users ALTER COLUMN id SET DEFAULT nextval('public.users_id_seq'::regclass);

ALTER TABLE ONLY public.wards ALTER COLUMN id SET DEFAULT nextval('public.wards_id_seq'::regclass);

ALTER TABLE ONLY public.amenities
    ADD CONSTRAINT amenities_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.amenity_listing
    ADD CONSTRAINT amenity_listing_pkey PRIMARY KEY (listing_id, amenity_id);

ALTER TABLE ONLY public.cities
    ADD CONSTRAINT cities_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.conversations
    ADD CONSTRAINT conversations_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.favorites
    ADD CONSTRAINT favorites_pkey PRIMARY KEY (user_id, listing_id);

ALTER TABLE ONLY public.listing_images
    ADD CONSTRAINT listing_images_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.listings
    ADD CONSTRAINT listings_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.messages
    ADD CONSTRAINT messages_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.reviews
    ADD CONSTRAINT reviews_listing_id_student_id_unique UNIQUE (listing_id, student_id);

ALTER TABLE ONLY public.reviews
    ADD CONSTRAINT reviews_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.schools
    ADD CONSTRAINT schools_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_email_unique UNIQUE (email);

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.wards
    ADD CONSTRAINT wards_pkey PRIMARY KEY (id);

CREATE INDEX conversations_landlord_id_index ON public.conversations USING btree (landlord_id);

CREATE INDEX conversations_student_id_index ON public.conversations USING btree (student_id);

CREATE UNIQUE INDEX conversations_user_pair_unique ON public.conversations USING btree (LEAST(student_id, landlord_id), GREATEST(student_id, landlord_id));

CREATE INDEX favorites_listing_id_index ON public.favorites USING btree (listing_id);

CREATE INDEX listings_address_trgm ON public.listings USING gin (address public.gin_trgm_ops);

CREATE INDEX listings_status_price_index ON public.listings USING btree (status, price);

CREATE INDEX listings_title_trgm ON public.listings USING gin (title public.gin_trgm_ops);

CREATE INDEX listings_user_id_index ON public.listings USING btree (user_id);

CREATE INDEX listings_ward_id_index ON public.listings USING btree (ward_id);

CREATE INDEX listings_ward_id_status_index ON public.listings USING btree (ward_id, status);

CREATE INDEX messages_conversation_id_id_index ON public.messages USING btree (conversation_id, id);

CREATE INDEX messages_deleted_at_index ON public.messages USING btree (deleted_at);

CREATE INDEX reviews_student_id_index ON public.reviews USING btree (student_id);

CREATE INDEX schools_ward_id_index ON public.schools USING btree (ward_id);

ALTER TABLE ONLY public.amenity_listing
    ADD CONSTRAINT amenity_listing_amenity_id_foreign FOREIGN KEY (amenity_id) REFERENCES public.amenities(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.amenity_listing
    ADD CONSTRAINT amenity_listing_listing_id_foreign FOREIGN KEY (listing_id) REFERENCES public.listings(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.conversations
    ADD CONSTRAINT conversations_landlord_id_foreign FOREIGN KEY (landlord_id) REFERENCES public.users(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.conversations
    ADD CONSTRAINT conversations_listing_id_foreign FOREIGN KEY (listing_id) REFERENCES public.listings(id) ON DELETE SET NULL;

ALTER TABLE ONLY public.conversations
    ADD CONSTRAINT conversations_student_id_foreign FOREIGN KEY (student_id) REFERENCES public.users(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.favorites
    ADD CONSTRAINT favorites_listing_id_foreign FOREIGN KEY (listing_id) REFERENCES public.listings(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.favorites
    ADD CONSTRAINT favorites_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.listing_images
    ADD CONSTRAINT listing_images_listing_id_foreign FOREIGN KEY (listing_id) REFERENCES public.listings(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.listings
    ADD CONSTRAINT listings_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.listings
    ADD CONSTRAINT listings_ward_id_foreign FOREIGN KEY (ward_id) REFERENCES public.wards(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.messages
    ADD CONSTRAINT messages_conversation_id_foreign FOREIGN KEY (conversation_id) REFERENCES public.conversations(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.messages
    ADD CONSTRAINT messages_sender_id_foreign FOREIGN KEY (sender_id) REFERENCES public.users(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.reviews
    ADD CONSTRAINT reviews_listing_id_foreign FOREIGN KEY (listing_id) REFERENCES public.listings(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.reviews
    ADD CONSTRAINT reviews_student_id_foreign FOREIGN KEY (student_id) REFERENCES public.users(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.schools
    ADD CONSTRAINT schools_city_id_foreign FOREIGN KEY (city_id) REFERENCES public.cities(id) ON DELETE SET NULL;

ALTER TABLE ONLY public.schools
    ADD CONSTRAINT schools_ward_id_foreign FOREIGN KEY (ward_id) REFERENCES public.wards(id) ON DELETE SET NULL;

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_school_id_foreign FOREIGN KEY (school_id) REFERENCES public.schools(id) ON DELETE SET NULL;

ALTER TABLE ONLY public.wards
    ADD CONSTRAINT wards_city_id_foreign FOREIGN KEY (city_id) REFERENCES public.cities(id) ON DELETE SET NULL;

